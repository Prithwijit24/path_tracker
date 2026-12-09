"""Main window: sidebar (Dashboard first), clock heartbeat, page wiring."""

import datetime as dt
import logging

from PySide6.QtCore import Qt, QTimer
from PySide6.QtWidgets import (
    QButtonGroup, QFrame, QHBoxLayout, QLabel, QMainWindow, QMessageBox,
    QPushButton, QSizePolicy, QStackedWidget, QVBoxLayout, QWidget,
)

from path_tracker.board import BoardPage
from path_tracker.clock import AnalogClock, UsageTracker, format_hms
from path_tracker.dashboard import DashboardPage
from path_tracker.detail import TopicDetailPage
from path_tracker.theme import elevate

log = logging.getLogger(__name__)


class MainWindow(QMainWindow):
    def __init__(self, db, repo, parent=None):
        super().__init__(parent)
        self.db = db
        self.repo = repo
        self.setWindowTitle("Path Tracker — 1-year learning path")
        self.resize(1320, 820)
        self.setMinimumSize(1020, 640)

        today = dt.date.today()
        self._initial_today = repo.get_usage(today)
        self.tracker = UsageTracker(
            on_flush=self._flush_usage_day,
            start=dt.datetime.now(),
            today_seconds=self._initial_today,
        )
        self._session_id = repo.start_session()
        self._ticks_since_flush = 0
        self._shown_date = today

        central = QWidget()
        central.setObjectName("appBackground")
        root = QHBoxLayout(central)
        root.setContentsMargins(0, 0, 0, 0)
        root.setSpacing(0)
        root.addWidget(self._build_sidebar())
        root.addWidget(self._build_main(), 1)
        self.setCentralWidget(central)

        self._clock_timer = QTimer(self)
        self._clock_timer.timeout.connect(self._tick)
        self._clock_timer.start(1000)
        self._tick()

        if db.recovered_message:
            self._show_banner(db.recovered_message)

    # -- sidebar ---------------------------------------------------------------------
    def _build_sidebar(self):
        side = QFrame(objectName="sidebar")
        side.setFixedWidth(232)
        side.setSizePolicy(QSizePolicy.Fixed, QSizePolicy.Expanding)
        lay = QVBoxLayout(side)
        lay.setContentsMargins(16, 18, 16, 16)
        lay.setSpacing(10)

        title = QLabel("Path Tracker")
        title.setObjectName("sidebarTitle")
        sub = QLabel("1-year learning path")
        sub.setObjectName("sidebarSub")
        lay.addWidget(title)
        lay.addWidget(sub)

        self._nav = QButtonGroup(self)
        self._nav.setExclusive(True)
        self._btn_dashboard = QPushButton("Dashboard")
        self._btn_dashboard.setObjectName("navButton")
        self._btn_dashboard.setCheckable(True)
        self._btn_dashboard.setChecked(True)
        self._btn_dashboard.clicked.connect(lambda: self._show_page(0))
        self._btn_board = QPushButton("Board")
        self._btn_board.setObjectName("navButton")
        self._btn_board.setCheckable(True)
        self._btn_board.clicked.connect(lambda: self._show_page(1))
        self._nav.addButton(self._btn_dashboard)
        self._nav.addButton(self._btn_board)
        lay.addWidget(self._btn_dashboard)
        lay.addWidget(self._btn_board)
        lay.addStretch(1)

        self._analog = AnalogClock()
        elevate(self._analog, blur=20, y=6, alpha=48)
        lay.addWidget(self._analog, 0, Qt.AlignHCenter)
        self._digital = QLabel("00:00:00")
        self._digital.setAlignment(Qt.AlignCenter)
        self._digital.setStyleSheet("font-size: 24px; font-weight: 800;")
        self._digital.setToolTip("Today's total focused (app-open) time")
        lay.addWidget(self._digital)
        today_label = QLabel("focused today", objectName="muted")
        today_label.setAlignment(Qt.AlignCenter)
        lay.addWidget(today_label)
        self._session_label = QLabel("this session 00:00:00", objectName="muted")
        self._session_label.setAlignment(Qt.AlignCenter)
        lay.addWidget(self._session_label)

        self._pause_btn = QPushButton("Pause clock")
        self._pause_btn.clicked.connect(self._toggle_pause)
        lay.addWidget(self._pause_btn)

        self._backup_btn = QPushButton("Backup now")
        self._backup_btn.clicked.connect(self._backup_now)
        lay.addWidget(self._backup_btn)
        foot = QLabel("Local DuckDB · data/", objectName="muted")
        foot.setAlignment(Qt.AlignCenter)
        lay.addWidget(foot)
        return side

    def _build_main(self):
        main = QWidget()
        lay = QVBoxLayout(main)
        lay.setContentsMargins(0, 0, 0, 0)
        self._banner_row = QHBoxLayout()
        lay.addLayout(self._banner_row)

        self.dashboard = DashboardPage(self.repo)
        self.board = BoardPage(self.repo)
        self.detail = TopicDetailPage(self.repo)
        self.board.topic_opened.connect(self._open_topic)
        self.detail.back_requested.connect(self._back_to_board)
        self.detail.topic_deleted.connect(self._back_to_board)

        self._stack = QStackedWidget()
        self._stack.addWidget(self.dashboard)
        self._stack.addWidget(self.board)
        self._stack.addWidget(self.detail)
        lay.addWidget(self._stack, 1)
        self.dashboard.refresh()
        return main

    # -- navigation ---------------------------------------------------------------------
    def _show_page(self, index):
        self._stack.setCurrentIndex(index)
        if index == 0:
            self._btn_dashboard.setChecked(True)
            self.dashboard.refresh()
        elif index == 1:
            self._btn_board.setChecked(True)
            self.board.refresh()

    def _open_topic(self, topic_id):
        self.detail.set_topic(topic_id)
        self._stack.setCurrentWidget(self.detail)
        self._btn_board.setChecked(True)

    def _back_to_board(self):
        self.board.refresh()
        self._stack.setCurrentWidget(self.board)
        self._btn_board.setChecked(True)

    def _show_banner(self, message):
        label = QLabel(message, objectName="banner")
        label.setWordWrap(True)
        close_btn = QPushButton("Dismiss")
        close_btn.clicked.connect(lambda: (label.deleteLater(), close_btn.deleteLater()))
        self._banner_row.addWidget(label, 1)
        self._banner_row.addWidget(close_btn)

    # -- clock ----------------------------------------------------------------------------
    def _flush_usage_day(self, day, seconds):
        self.repo.add_usage(day, seconds)

    def _flush_tracker(self):
        pending = self.tracker.flush()
        total = sum(pending.values())
        if total:
            try:
                self.repo.heartbeat_session(self._session_id, total)
            except Exception:
                log.exception("session heartbeat failed (usage already saved)")
        return pending

    def _tick(self):
        self.tracker.advance(dt.datetime.now())
        display = self.tracker.display_seconds()
        self._analog.set_seconds(display)
        self._digital.setText(format_hms(display))
        self._session_label.setText(
            "this session " + format_hms(display - self._initial_today)
        )
        self._ticks_since_flush += 1
        if self._ticks_since_flush >= 15:
            self._ticks_since_flush = 0
            try:
                self._flush_tracker()
            except Exception:
                log.exception("clock flush failed; will retry next cycle")
        if self.tracker.current_date() != self._shown_date:
            self._shown_date = self.tracker.current_date()
            self._initial_today = 0
            try:
                self.dashboard.refresh()
            except Exception:
                log.exception("dashboard refresh after midnight failed")

    def _toggle_pause(self):
        if self.tracker.paused:
            self.tracker.resume()
            self._pause_btn.setText("Pause clock")
        else:
            self.tracker.pause()
            try:
                self._flush_tracker()
            except Exception:
                log.exception("flush on pause failed")
            self._pause_btn.setText("Resume clock")
            self.dashboard.refresh()

    def _backup_now(self):
        try:
            path = self.db.backup()
        except Exception as exc:
            log.exception("manual backup failed")
            QMessageBox.critical(self, "Backup failed", str(exc))
            return
        QMessageBox.information(
            self, "Backup saved",
            f"Backup written to:\n{path}\n\nKeep the data/ folder safe.")

    # -- shutdown ----------------------------------------------------------------------------
    def closeEvent(self, event):
        try:
            self.tracker.advance(dt.datetime.now())
            self._flush_tracker()
            self.repo.close_session(self._session_id)
        except Exception:
            log.exception("flush on close failed — today's last seconds may be lost")
        super().closeEvent(event)
