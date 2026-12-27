use anyhow::{Context, Result};
use chrono::Local;
use duckdb::Connection;
use std::fs;
use std::path::{Path, PathBuf};

pub const SCHEMA_VERSION: i32 = 1;
const KEEP_BACKUPS: usize = 7;

pub struct Database {
    pub path: PathBuf,
    pub backups_dir: PathBuf,
    pub con: Connection,
    pub recovered_message: Option<String>,
}

impl Database {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("create data dir {}", parent.display()))?;
        }
        let backups_dir = path.parent().unwrap_or_else(|| Path::new(".")).join("backups");
        match Self::connect(&path, backups_dir.clone()) {
            Ok(db) => Ok(db),
            Err(err) => {
                let (con, recovered_message) = recover(&path, &backups_dir, &err)?;
                Ok(Self { path, backups_dir, con, recovered_message: Some(recovered_message) })
            }
        }
    }

    fn connect(path: &Path, backups_dir: PathBuf) -> Result<Self> {
        let con = Connection::open(path).with_context(|| format!("open db {}", path.display()))?;
        migrate(&con)?;
        Ok(Self { path: path.to_path_buf(), backups_dir, con, recovered_message: None })
    }

    pub fn backup(&self) -> Result<PathBuf> {
        fs::create_dir_all(&self.backups_dir)?;
        let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
        let name = format!(
            "{}-{}.duckdb",
            self.path.file_stem().and_then(|s| s.to_str()).unwrap_or("path_tracker"),
            stamp
        );
        let dest = self.backups_dir.join(name);
        // Use duckdb CHECKPOINT+copy via file copy while connection is open is risky;
        // safest simple route: run CHECKPOINT then copy.
        self.con.execute_batch("CHECKPOINT;").context("checkpoint before backup")?;
        fs::copy(&self.path, &dest).with_context(|| format!("copy backup to {}", dest.display()))?;
        prune_backups(&self.backups_dir)?;
        Ok(dest)
    }

    pub fn backup_if_needed_today(&self) -> Result<Option<PathBuf>> {
        let today = Local::now().format("%Y%m%d").to_string();
        if self.backups_dir.exists() {
            for entry in fs::read_dir(&self.backups_dir)? {
                let entry = entry?;
                if entry.file_name().to_string_lossy().contains(&today) {
                    return Ok(None);
                }
            }
        }
        self.backup().map(Some)
    }
}

fn migrate(con: &Connection) -> Result<()> {
    con.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS topics (
            id VARCHAR PRIMARY KEY,
            category VARCHAR NOT NULL CHECK (category IN ('theoretical','technical','soft_skills')),
            title VARCHAR NOT NULL,
            description VARCHAR NOT NULL DEFAULT '',
            created_at TIMESTAMP NOT NULL,
            updated_at TIMESTAMP NOT NULL
        );
        CREATE TABLE IF NOT EXISTS subtopics (
            id VARCHAR PRIMARY KEY,
            topic_id VARCHAR NOT NULL REFERENCES topics(id),
            title VARCHAR NOT NULL,
            description VARCHAR NOT NULL DEFAULT '',
            sort_order INTEGER NOT NULL DEFAULT 0,
            created_at TIMESTAMP NOT NULL,
            updated_at TIMESTAMP NOT NULL
        );
        CREATE TABLE IF NOT EXISTS tasks (
            id VARCHAR PRIMARY KEY,
            subtopic_id VARCHAR NOT NULL REFERENCES subtopics(id),
            title VARCHAR NOT NULL,
            notes VARCHAR NOT NULL DEFAULT '',
            task_date DATE NOT NULL,
            status VARCHAR NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','completed')),
            completed_at TIMESTAMP,
            created_at TIMESTAMP NOT NULL,
            updated_at TIMESTAMP NOT NULL
        );
        CREATE TABLE IF NOT EXISTS daily_usage (
            usage_date DATE PRIMARY KEY,
            total_seconds BIGINT NOT NULL DEFAULT 0,
            updated_at TIMESTAMP NOT NULL
        );
        CREATE TABLE IF NOT EXISTS usage_sessions (
            id VARCHAR PRIMARY KEY,
            session_date DATE NOT NULL,
            started_at TIMESTAMP NOT NULL,
            ended_at TIMESTAMP,
            seconds BIGINT NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS schema_meta (key VARCHAR PRIMARY KEY, value VARCHAR NOT NULL);
        CREATE INDEX IF NOT EXISTS idx_tasks_date ON tasks(task_date);
        CREATE INDEX IF NOT EXISTS idx_tasks_status ON tasks(status);
        CREATE INDEX IF NOT EXISTS idx_tasks_subtopic ON tasks(subtopic_id);
        CREATE INDEX IF NOT EXISTS idx_subtopics_topic ON subtopics(topic_id);
        "#,
    ).context("migrate schema")?;

    let mut stmt = con.prepare("SELECT value FROM schema_meta WHERE key='schema_version'")?;
    let existing: Option<String> = stmt.query_row([], |r| r.get(0)).ok();
    match existing {
        Some(v) if v.parse::<i32>().unwrap_or(0) >= SCHEMA_VERSION => {}
        Some(_) => {
            con.execute("UPDATE schema_meta SET value=? WHERE key='schema_version'", [SCHEMA_VERSION.to_string()])?;
        }
        None => {
            con.execute("INSERT INTO schema_meta VALUES ('schema_version', ?)", [SCHEMA_VERSION.to_string()])?;
        }
    }
    Ok(())
}

fn recover(path: &Path, backups_dir: &Path, err: &anyhow::Error) -> Result<(Connection, String)> {
    let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
    if path.exists() {
        let broken = path.with_file_name(format!(
            "{}.corrupt-{}",
            path.file_name().and_then(|s| s.to_str()).unwrap_or("db"),
            stamp
        ));
        let _ = fs::rename(path, &broken);
        let wal = PathBuf::from(format!("{}.wal", path.display()));
        if wal.exists() {
            let _ = fs::rename(&wal, broken.with_extension("duckdb.wal"));
        }
    }
    if let Some(backup) = latest_backup(backups_dir) {
        if fs::copy(&backup, path).is_ok() {
            if let Ok(con) = Connection::open(path) {
                if migrate(&con).is_ok() {
                    return Ok((con, format!("Data file was unreadable ({}). Restored from backup {}.", err, backup.file_name().unwrap_or_default().to_string_lossy())));
                }
            }
        }
        // Backup was also unusable: fall through to a fresh DB.
        let _ = fs::remove_file(path);
    }
    let con = Connection::open(path).context("open fresh db after corruption")?;
    migrate(&con)?;
    Ok((con, format!("Data file was unreadable ({err}); backup was unavailable or also unreadable. Started fresh; corrupt file preserved.")))
}

fn latest_backup(dir: &Path) -> Option<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir).ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("duckdb"))
        .collect();
    files.sort();
    files.pop()
}

fn prune_backups(dir: &Path) -> Result<()> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("duckdb"))
        .collect();
    files.sort();
    if files.len() > KEEP_BACKUPS {
        for old in &files[..files.len() - KEEP_BACKUPS] {
            let _ = fs::remove_file(old);
        }
    }
    Ok(())
}
