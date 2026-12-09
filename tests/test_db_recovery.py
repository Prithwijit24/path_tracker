import datetime as dt

from path_tracker.db import Database
from path_tracker.repository import Repository


def test_fresh_db_is_created(tmp_path):
    db = Database(tmp_path / "new.duckdb")
    repo = Repository(db)
    topic = repo.create_topic("technical", "Python")
    assert repo.get_topic(topic) is not None
    db.close()


def test_corrupt_db_recovers_from_backup(tmp_path):
    path = tmp_path / "app.duckdb"
    db = Database(path)
    repo = Repository(db)
    repo.create_topic("theoretical", "Keep me")
    backup = db.backup()
    assert backup is not None and backup.exists()
    db.close()

    path.write_bytes(b"this is not a duckdb file" * 100)  # corrupt it
    db2 = Database(path)
    assert db2.recovered_message  # user gets told, not a blank crash
    repo2 = Repository(db2)
    titles = [t["title"] for t in repo2.list_topics()]
    assert "Keep me" in titles  # restored from backup
    db2.close()


def test_corrupt_db_without_backup_starts_fresh(tmp_path):
    path = tmp_path / "app.duckdb"
    path.write_bytes(b"garbage" * 100)
    db = Database(path)
    assert db.recovered_message
    assert Repository(db).list_topics() == []
    db.close()


def test_daily_backup_only_once_per_day(tmp_path):
    db = Database(tmp_path / "app.duckdb")
    Repository(db).create_topic("technical", "Python")
    assert db.backup_if_needed_today() is not None
    assert db.backup_if_needed_today() is None  # already backed up today
    db.close()
