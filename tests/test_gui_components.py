"""Component-level tests: every interactive control is exercised.

Runs headless (QT_QPA_PLATFORM=offscreen) and asserts on *behaviour*,
not just that widgets exist: buttons mutate the DB, dialogs validate,
signals navigate, charts paint, errors stay contained.

Run: .venv/bin/python -m pytest tests/test_gui_components.py -q
"""

import os
import tempfile
import datetime as dt
from pathlib import Path

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

import pytest
from PySide6.QtCore import QPoint, Qt
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QCheckBox, QDialog, QLabel, QPushButton

import path_tracker.board as board_mod
import path_tracker.dashboard as dashboard_mod
import path_tracker.detail as detail_mod
import path_tracker.dialogs as dialogs_mod
from path_tracker.clock import AnalogClock, format_hms
from path_tracker.dashboard import BarChartWidget, DonutWidget, DashboardPage, HeatmapWidget
from path_tracker.db import Database
from path_tracker.main_window import MainWindow
from path_tracker.repository import Repository
from path_tracker.theme import COLORS, build_qss

TODAY = dt.date.today()


@pytest.fixture(scope="session")
def qapp():
    app = QApplication.instance() or QApplication([])
    app.setStyleSheet(build_qss())
    return app


@pytest.fixture()
def env(qapp):
    db = Database(Path(tempfile.mkdtemp()) / "gui.duckdb")
    repo = Repository(db)
    win = MainWindow(db, repo)
    win.show()
    qapp.processEvents()
    yield win, db, repo
    win.close()
    qapp.processEvents()
    db.close()


# -- helpers ---------------------------------------------------------------------------
def buttons(widget, text=None, object_name=None):
    found = widget.findChildren(QPushButton)
    return [b for b in found
            if (text is None or b.text() == text)
            and (object_name is None or b.objectName() == object_name)]


def one(widget, text=None, object_name=None):
    matches = buttons(widget, text, object_name)
    assert matches, f"No button text={text!r} objectName={object_name!r}"
    return matches[0]


def fake_dialog(monkeypatch, module, name, values):
    class Fake:
        def __init__(self, *args, **kwargs):
            pass

        def exec(self):
            return QDialog.Accepted

        def values(self):
            return values

    monkeypatch.setattr(module, name, Fake, raising=False)


def panel_by_title(win, title):
    from PySide6.QtWidgets import QFrame
    matches = [f for f in win.detail.findChildren(QFrame, "panel")
               if any(title in label.text() for label in f.findChildren(QLabel))]
    if not matches:
        raise AssertionError(f"No subtopic panel containing {title!r}")
    return matches[-1]  # last = newest; stale panels await deleteLater()


def seed(repo, category="technical", title="Python", overdue=True):
    tid = repo.create_topic(category, title)
    sid = repo.create_subtopic(tid, "Basics")
    t = repo.create_task(sid, "Read docs", TODAY)
    repo.set_task_completed(t, True)
    if overdue:
        repo.create_task(sid, "Old task", TODAY - dt.timedelta(days=3))
    repo.add_usage(TODAY, 1800)
    return tid, sid


# -- shell / navigation -----------------------------------------------------------------
def test_shell_components_present(env):
    win, _, _ = env
    assert win._stack.currentWidget() is win.dashboard       # dashboard is the first page
    assert one(win, "Dashboard").objectName() == "navButton"
    assert one(win, "Board").objectName() == "navButton"
    assert one(win, "Pause clock")
    assert one(win, "Backup now")
    assert win.findChildren(AnalogClock), "analog clock widget missing"
    assert len(buttons(win, object_name="segmentButton")) == 5


def test_nav_buttons_switch_pages_and_sync_highlight(env):
    win, _, _ = env
    one(win, "Board").click()
    assert win._stack.currentWidget() is win.board
    assert one(win, "Board").isChecked()
    one(win, "Dashboard").click()
    assert win._stack.currentWidget() is win.dashboard
    assert one(win, "Dashboard").isChecked()


# -- board -----------------------------------------------------------------------------
def test_board_add_topic_plus_button(env, monkeypatch):
    win, _, repo = env
    win._show_page(1)
    plus_buttons = buttons(win.board, "+")
    assert len(plus_buttons) == 3, "one + button per category column"
    fake_dialog(monkeypatch, board_mod, "TopicDialog", ("technical", "FastAPI", "web"))
    plus_buttons[1].click()                                   # technical column
    titles = [t["title"] for t in repo.list_topics("technical")]
    assert "FastAPI" in titles
    assert any("FastAPI" in l.text() for l in win.board.findChildren(QLabel))


def test_board_add_topic_cancel_and_empty_title(env, monkeypatch):
    win, _, repo = env
    win._show_page(1)

    class Cancel:
        def __init__(self, *a, **k):
            pass

        def exec(self):
            return QDialog.Rejected

    monkeypatch.setattr(board_mod, "TopicDialog", Cancel)
    buttons(win.board, "+")[0].click()
    assert repo.list_topics() == [], "Cancel must not create anything"

    class EmptyValidated:
        def __init__(self, *a, **k):
            pass

        def exec(self):
            return QDialog.Accepted

        def values(self):
            return ("technical", "   ", "")

    monkeypatch.setattr(board_mod, "TopicDialog", EmptyValidated)
    monkeypatch.setattr(board_mod, "show_error", lambda *_: None)
    buttons(win.board, "+")[0].click()
    assert repo.list_topics() == [], "repository rejects blank titles"


def test_topic_card_open_by_double_click_and_button(env):
    win, _, repo = env
    tid, _ = seed(repo)
    win._show_page(1)
    card = next(c for c in win.board.findChildren(board_mod.TopicCard)
                if c.topic["id"] == tid)

    QTest.mouseDClick(card, Qt.LeftButton, pos=QPoint(4, 4))
    qapp = QApplication.instance()
    qapp.processEvents()
    assert win._stack.currentWidget() is win.detail
    assert win.detail.topic_id == tid

    win._back_to_board()
    one(win.board, "Open →").click()
    assert win._stack.currentWidget() is win.detail


def test_board_edit_and_delete_with_confirmation(env, monkeypatch):
    win, _, repo = env
    tid, _ = seed(repo)
    win._show_page(1)

    fake_dialog(monkeypatch, board_mod, "TopicDialog", ("soft_skills", "Renamed", "note"))
    one(win.board, "Edit").click()
    assert repo.get_topic(tid)["title"] == "Renamed"

    monkeypatch.setattr(board_mod, "confirm", lambda *_: False)
    one(win.board, "Delete").click()
    assert repo.get_topic(tid) is not None, "Cancel must not delete"

    monkeypatch.setattr(board_mod, "confirm", lambda *_: True)
    one(win.board, "Delete").click()
    assert repo.get_topic(tid) is None
    assert repo.list_topics() == []


def test_board_error_isolation_when_db_unavailable(env, monkeypatch):
    win, db, _ = env
    win._show_page(1)
    errors = []
    monkeypatch.setattr(board_mod, "show_error",
                        lambda parent, title, msg: errors.append(title))
    db.close()
    win._show_page(0)   # dashboard refresh while DB closed
    win._show_page(1)   # board refresh while DB closed
    assert not win.dashboard._error_label.isHidden(), "dashboard reports inline error"
    assert win._stack.currentWidget() is win.board, "app survives DB failure"


# -- detail pane ------------------------------------------------------------------------
def test_detail_add_subtopic_task_and_complete(env, monkeypatch):
    win, _, repo = env
    qapp = QApplication.instance()
    tid, _ = seed(repo, overdue=False)
    win._show_page(1)
    win._open_topic(tid)

    fake_dialog(monkeypatch, detail_mod, "SubtopicDialog", ("Advanced", "deep dive"))
    one(win.detail, "+ Add subtopic").click()
    qapp.processEvents()
    subs = repo.list_subtopics(tid)
    assert any(s["title"] == "Advanced" for s in subs)

    fake_dialog(monkeypatch, detail_mod, "TaskDialog",
                ("Write notes", TODAY, "remember formulas"))
    one(panel_by_title(win, "Advanced"), "+ Task").click()
    qapp.processEvents()
    sub_id = next(s["id"] for s in subs if s["title"] == "Advanced")
    tasks = repo.list_tasks(sub_id)
    assert tasks[0]["title"] == "Write notes"
    assert tasks[0]["task_date"] == TODAY

    panel = panel_by_title(win, "Advanced")
    checkbox = panel.findChildren(QCheckBox)[0]
    assert not checkbox.isChecked()
    checkbox.setChecked(True)
    qapp.processEvents()
    qapp.processEvents()
    task = repo.list_tasks(sub_id)[0]
    assert task["status"] == "completed" and task["completed_at"] is not None

    # uncheck restores pending
    panel_by_title(win, "Advanced").findChildren(QCheckBox)[0].setChecked(False)
    qapp.processEvents()
    assert repo.list_tasks(sub_id)[0]["status"] == "pending"


def test_detail_edit_and_delete_subtopic_and_task(env, monkeypatch):
    win, _, repo = env
    tid, sid = seed(repo)
    win._open_topic(tid)

    fake_dialog(monkeypatch, detail_mod, "TaskDialog", ("Edited task", TODAY, "notes"))
    panel = panel_by_title(win, "Basics")
    buttons(panel, "Edit")[-1].click()          # last Edit = a task row, not the subtopic
    assert any(t["title"] == "Edited task" for t in repo.list_tasks(sid))

    monkeypatch.setattr(detail_mod, "confirm", lambda *_: True)
    panel = panel_by_title(win, "Basics")
    buttons(panel, "Delete")[-1].click()         # last Delete = that task row
    assert len(repo.list_tasks(sid)) == 1

    fake_dialog(monkeypatch, detail_mod, "SubtopicDialog", ("Renamed sub", "desc"))
    buttons(panel, "Edit")[0].click()            # first Edit = subtopic header
    assert repo.list_subtopics(tid)[0]["title"] == "Renamed sub"

    panel = panel_by_title(win, "Renamed sub")
    buttons(panel, "Delete")[0].click()          # subtopic delete cascades its task
    assert repo.list_subtopics(tid) == []
    assert repo.list_tasks(sid) == []


def test_detail_delete_topic_navigates_back(env, monkeypatch):
    win, _, repo = env
    tid, _ = seed(repo)
    win._open_topic(tid)
    monkeypatch.setattr(detail_mod, "confirm", lambda *_: True)
    one(win.detail, "Delete topic").click()
    assert repo.get_topic(tid) is None
    assert win._stack.currentWidget() is win.board


# -- dialogs ---------------------------------------------------------------------------
def test_dialogs_validate_and_return_values(qapp):
    empty = dialogs_mod.TopicDialog(None, category="technical")
    assert empty.validate() is False
    empty.title_edit.setText("  ")
    assert empty.validate() is False
    empty.title_edit.setText("  Algorithms  ")
    empty.desc_edit.setPlainText("notes")
    assert empty.validate() is True
    assert empty.values() == ("technical", "Algorithms", "notes")

    sub = dialogs_mod.SubtopicDialog(None)
    assert sub.validate() is False
    sub.title_edit.setText("Graphs")
    assert sub.values() == ("Graphs", "")

    task = dialogs_mod.TaskDialog(None)
    assert task.validate() is False
    task.title_edit.setText("Study")
    day, month, year = TODAY.day, TODAY.month, TODAY.year
    from PySide6.QtCore import QDate
    task.date_edit.setDate(QDate(year, month, day))
    assert task.values() == ("Study", TODAY, "")


# -- clock -----------------------------------------------------------------------------
def test_clock_controls_and_persistence(env):
    win, _, repo = env
    one(win, "Pause clock").click()
    assert win.tracker.paused and one(win, "Resume clock").text() == "Resume clock"
    one(win, "Resume clock").click()
    assert not win.tracker.paused and one(win, "Pause clock").text() == "Pause clock"

    before = repo.get_usage(TODAY)
    win.tracker.advance(dt.datetime.now() + dt.timedelta(seconds=75))
    win._flush_tracker()
    win._tick()
    assert repo.get_usage(TODAY) == before + 75
    assert format_hms(before + 75) == win._digital.text()


def test_backup_button_writes_file(env, monkeypatch):
    win, db, _ = env
    messages = []
    from PySide6.QtWidgets import QMessageBox
    monkeypatch.setattr(win, "_msgbox_info", lambda text: messages.append(text), raising=False)
    # replace the module's QMessageBox with a spy to avoid a modal dialog
    class SpyBox:
        @staticmethod
        def information(*args):
            messages.append(args[-1])

        @staticmethod
        def critical(*args):
            messages.append(args[-1])

    import path_tracker.main_window as main_mod
    monkeypatch.setattr(main_mod, "QMessageBox", SpyBox)
    one(win, "Backup now").click()
    assert messages and "Backup written to:" in messages[-1]
    assert list(db.backups_dir.glob("*.duckdb")), "backup file created"


# -- dashboard range toggle & charts ----------------------------------------------------
def test_range_toggle_all_modes_and_custom(env):
    win, _, _ = env
    for label, kind in [("Daily", "daily"), ("Weekly", "weekly"),
                        ("Monthly", "monthly"), ("Yearly", "yearly")]:
        one(win.dashboard, label, "segmentButton").click()
        assert win.dashboard._range == kind
        assert win.dashboard._error_label.isHidden()
    one(win.dashboard, "Custom", "segmentButton").click()
    assert win.dashboard._apply_custom.isEnabled()
    assert win.dashboard._custom_start.isEnabled()
    win.dashboard._apply_custom.click()
    assert win.dashboard._error_label.isHidden()

    d = win.dashboard._custom_start.date().addDays(-1)
    win.dashboard._custom_start.setDate(win.dashboard._custom_end.date().addDays(-5))
    win.dashboard._custom_end.setDate(d)
    win.dashboard._apply_custom.click()
    assert not win.dashboard._error_label.isHidden(), "invalid range shows inline error"
    assert win._stack.currentWidget() is win.dashboard, "app survives invalid range"


@pytest.mark.parametrize("widget_cls", [BarChartWidget, DonutWidget, HeatmapWidget])
def test_charts_paint_with_data_and_empty(qapp, widget_cls):
    w = widget_cls(COLORS["accent"]) if widget_cls is BarChartWidget else widget_cls()
    w.set_data([]) if widget_cls is BarChartWidget else w.set_data({} if widget_cls is HeatmapWidget else [])
    w.grab()
    if widget_cls is BarChartWidget:
        w.set_data([("09 Dec", 30), ("10 Dec", 45)])
    elif widget_cls is DonutWidget:
        w.set_data([("A", 2, "#5856D6"), ("B", 1, "#008C99")])
    else:
        w.set_data({TODAY: 3600, TODAY - dt.timedelta(days=1): 1800})
    w.grab()
    assert not w.grab().isNull()


def test_dashboard_empty_states(env):
    win, _, _ = env
    win.dashboard.refresh()
    kpis = [l for l in win.dashboard.findChildren(QLabel)
            if l.objectName() == "kpiValue"]
    assert kpis and all(l.text() for l in kpis)
    assert len(win.dashboard.findChildren(BarChartWidget)) >= 2
