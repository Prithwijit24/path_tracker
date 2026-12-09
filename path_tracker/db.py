"""Local DuckDB storage: connect, migrate, backup, corrupt-DB recovery."""

import datetime as dt
import logging
import shutil
from pathlib import Path

import duckdb

log = logging.getLogger(__name__)

SCHEMA_VERSION = 1
KEEP_BACKUPS = 7

_SCHEMA = """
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
    total_seconds INTEGER NOT NULL DEFAULT 0,
    updated_at TIMESTAMP NOT NULL
);
CREATE TABLE IF NOT EXISTS usage_sessions (
    id VARCHAR PRIMARY KEY,
    session_date DATE NOT NULL,
    started_at TIMESTAMP NOT NULL,
    ended_at TIMESTAMP,
    seconds INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS schema_meta (
    key VARCHAR PRIMARY KEY,
    value VARCHAR NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tasks_date ON tasks(task_date);
CREATE INDEX IF NOT EXISTS idx_tasks_status ON tasks(status);
CREATE INDEX IF NOT EXISTS idx_tasks_subtopic ON tasks(subtopic_id);
CREATE INDEX IF NOT EXISTS idx_subtopics_topic ON subtopics(topic_id);
CREATE INDEX IF NOT EXISTS idx_sessions_open ON usage_sessions(ended_at);
"""


class Database:
    """Owns the single DuckDB connection; recovers instead of crashing."""

    def __init__(self, path):
        self.path = Path(path)
        self.backups_dir = self.path.parent / "backups"
        self.recovered_message = None
        self._con = None
        self.path.parent.mkdir(parents=True, exist_ok=True)
        try:
            self._connect_and_migrate()
        except Exception as exc:  # corrupt / unreadable file -> recover
            log.exception("Database at %s failed to open; attempting recovery", self.path)
            self.recovered_message = self._recover(exc)

    # -- lifecycle ---------------------------------------------------------
    def _connect_and_migrate(self):
        self._con = duckdb.connect(str(self.path))
        self._migrate()

    def _migrate(self):
        self._con.execute(_SCHEMA)
        row = self._con.execute(
            "SELECT value FROM schema_meta WHERE key='schema_version'"
        ).fetchone()
        version = int(row[0]) if row else SCHEMA_VERSION
        if version < SCHEMA_VERSION:
            self._con.execute(
                "INSERT OR REPLACE INTO schema_meta VALUES ('schema_version', ?)",
                [str(SCHEMA_VERSION)],
            )
        elif row is None:
            self._con.execute(
                "INSERT INTO schema_meta VALUES ('schema_version', ?)",
                [str(SCHEMA_VERSION)],
            )

    def _recover(self, exc):
        stamp = dt.datetime.now().strftime("%Y%m%d-%H%M%S")
        if self._con is not None:
            try:
                self._con.close()
            except Exception:
                pass
            self._con = None
        if self.path.exists():  # keep the bad file for inspection, never delete silently
            broken = self.path.with_name(f"{self.path.name}.corrupt-{stamp}")
            shutil.move(str(self.path), str(broken))
            for suffix in (".wal",):
                wal = self.path.with_name(self.path.name + suffix)
                if wal.exists():
                    shutil.move(str(wal), str(broken) + suffix)
        backup = self._latest_backup()
        if backup is not None:
            shutil.copy2(backup, self.path)
            self._connect_and_migrate()
            return (
                f"Your data file was unreadable ({exc.__class__.__name__}). "
                f"It was preserved and your data was restored from backup "
                f"{backup.name}."
            )
        self._connect_and_migrate()
        return (
            "Your data file was unreadable and no backup was available, "
            "so a fresh database was created. The old file was preserved "
            "next to it (.corrupt-*)."
        )

    @property
    def con(self):
        if self._con is None:
            raise RuntimeError("Database is closed")
        return self._con

    def close(self):
        if self._con is not None:
            try:
                self._con.close()
            finally:
                self._con = None

    # -- backups -------------------------------------------------------------
    def _latest_backup(self):
        if not self.backups_dir.exists():
            return None
        backups = sorted(self.backups_dir.glob("*.duckdb"))
        return backups[-1] if backups else None

    def backup(self):
        """Copy the DB file (connection closed during copy), prune old ones."""
        if self._con is None or not self.path.exists():
            return None
        self.backups_dir.mkdir(parents=True, exist_ok=True)
        stamp = dt.datetime.now().strftime("%Y%m%d-%H%M%S")
        dest = self.backups_dir / f"{self.path.stem}-{stamp}.duckdb"
        self.close()
        try:
            shutil.copy2(self.path, dest)
        finally:
            self._connect_and_migrate()
        backups = sorted(self.backups_dir.glob("*.duckdb"))
        for old in backups[:-KEEP_BACKUPS]:
            old.unlink(missing_ok=True)
        return dest

    def backup_if_needed_today(self):
        today = dt.date.today().strftime("%Y%m%d")
        if self.backups_dir.exists():
            if any(today in p.name for p in self.backups_dir.glob("*.duckdb")):
                return None
        return self.backup()
