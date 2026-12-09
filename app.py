"""Path Tracker entrypoint: logging, single-instance guard, DB boot, run."""

import logging
import logging.handlers
import sys
from pathlib import Path

from PySide6.QtWidgets import QApplication, QMessageBox
from PySide6.QtCore import QLockFile

from path_tracker.db import Database
from path_tracker.main_window import MainWindow
from path_tracker.repository import Repository
from path_tracker.theme import build_qss

BASE_DIR = Path(__file__).resolve().parent
DATA_DIR = BASE_DIR / "data"
LOG_DIR = BASE_DIR / "logs"


def _setup_logging():
    LOG_DIR.mkdir(parents=True, exist_ok=True)
    handler = logging.handlers.RotatingFileHandler(
        LOG_DIR / "app.log", maxBytes=1_000_000, backupCount=3, encoding="utf-8")
    handler.setFormatter(logging.Formatter(
        "%(asctime)s %(levelname)s %(name)s: %(message)s"))
    logging.basicConfig(level=logging.INFO, handlers=[handler])


def main():
    _setup_logging()
    log = logging.getLogger("path_tracker")
    app = QApplication(sys.argv)
    app.setApplicationName("Path Tracker")
    app.setStyleSheet(build_qss())

    DATA_DIR.mkdir(parents=True, exist_ok=True)
    lock = QLockFile(str(DATA_DIR / "path_tracker.lock"))
    lock.setStaleLockTime(0)
    if not lock.tryLock(100):
        # A second process would fight over the DuckDB file lock.
        QMessageBox.critical(
            None, "Path Tracker already running",
            "Path Tracker is already open. Close the existing window first "
            "(two copies cannot share the local database safely).")
        return 0

    db = Database(DATA_DIR / "path_tracker.duckdb")
    repo = Repository(db)
    try:
        db.backup_if_needed_today()
    except Exception:
        log.exception("startup backup failed (continuing)")
    try:
        recovered = repo.recover_orphan_sessions()
        if recovered:
            log.info("recovered %d orphan clock session(s) from a previous crash", recovered)
    except Exception:
        log.exception("orphan session recovery failed (continuing)")

    window = MainWindow(db, repo)
    window.show()
    try:
        return app.exec()
    finally:
        db.close()


if __name__ == "__main__":
    sys.exit(main())
