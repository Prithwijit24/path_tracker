"""Topic detail pane: subtopics and their daywise tasks."""

import datetime as dt
import logging
from itertools import groupby

from PySide6.QtCore import Qt, Signal
from PySide6.QtGui import QFont
from PySide6.QtWidgets import (
    QCheckBox, QFrame, QHBoxLayout, QLabel, QPushButton, QScrollArea,
    QVBoxLayout, QWidget,
)

from path_tracker.board import clear_layout
from path_tracker.dialogs import SubtopicDialog, TaskDialog, confirm, show_error
from path_tracker.repository import CATEGORY_LABELS
from path_tracker.theme import CATEGORY_COLORS, elevate

log = logging.getLogger(__name__)


def _date_heading(day):
    text = day.strftime("%a, %d %b %Y")
    today = dt.date.today()
    if day == today:
        text += "  ·  Today"
    elif day < today:
        text += "  ·  Overdue"
    return text


class TopicDetailPage(QWidget):
    back_requested = Signal()
    topic_deleted = Signal()

    def __init__(self, repo, parent=None):
        super().__init__(parent)
        self.repo = repo
        self.topic_id = None
        self._content = QVBoxLayout()
        root = QVBoxLayout(self)
        root.setContentsMargins(20, 16, 20, 16)
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QFrame.NoFrame)
        host = QWidget()
        host.setLayout(self._content)
        scroll.setWidget(host)
        root.addWidget(scroll)

    def set_topic(self, topic_id):
        self.topic_id = topic_id
        self.refresh()

    # -- rendering ------------------------------------------------------------------
    def refresh(self):
        clear_layout(self._content)
        if not self.topic_id:
            return
        try:
            topic = self.repo.get_topic(self.topic_id)
            if topic is None:
                raise ValueError("This topic no longer exists.")
            subtopics = self.repo.list_subtopics(self.topic_id)
        except Exception as exc:
            log.exception("Failed to load topic detail")
            err = QLabel(f"Could not load this topic.\n{exc}")
            err.setObjectName("muted")
            self._content.addWidget(err)
            self._content.addStretch(1)
            return

        # header
        top = QHBoxLayout()
        back = QPushButton("← Back to board")
        back.clicked.connect(self.back_requested)
        top.addWidget(back)
        top.addStretch(1)
        edit_btn = QPushButton("Edit topic")
        edit_btn.clicked.connect(lambda: self._edit_topic(topic))
        del_btn = QPushButton("Delete topic")
        del_btn.setObjectName("dangerButton")
        del_btn.clicked.connect(lambda: self._delete_topic(topic))
        top.addWidget(edit_btn)
        top.addWidget(del_btn)
        self._content.addLayout(top)

        title = QLabel(topic["title"])
        title.setObjectName("pageTitle")
        title.setWordWrap(True)
        self._content.addWidget(title)
        color = CATEGORY_COLORS[topic["category"]]
        meta = QLabel(
            f"● {CATEGORY_LABELS[topic['category']]}   ·   "
            f"{topic['subtopic_count']} subtopic(s) · "
            f"{topic['task_completed']}/{topic['task_total']} tasks done"
        )
        meta.setStyleSheet(f"color: {color}; font-weight: 700;")
        self._content.addWidget(meta)
        if topic["description"]:
            desc = QLabel(topic["description"])
            desc.setWordWrap(True)
            desc.setObjectName("muted")
            self._content.addWidget(desc)

        add_row = QHBoxLayout()
        add_sub = QPushButton("+ Add subtopic")
        add_sub.setObjectName("addButton")
        add_sub.clicked.connect(lambda: self._add_subtopic())
        add_row.addWidget(add_sub)
        add_row.addStretch(1)
        self._content.addLayout(add_row)

        if not subtopics:
            empty = QLabel(
                "No subtopics yet. Press “+ Add subtopic”, then add daywise "
                "tasks inside each subtopic."
            )
            empty.setObjectName("muted")
            self._content.addWidget(empty)
        for sub in subtopics:
            self._content.addWidget(self._subtopic_panel(sub, topic))
        self._content.addStretch(1)

    def _subtopic_panel(self, sub, topic):
        panel = QFrame(objectName="panel")
        elevate(panel, blur=16, y=5, alpha=38)
        layout = QVBoxLayout(panel)
        layout.setContentsMargins(14, 12, 14, 12)
        layout.setSpacing(8)

        header = QHBoxLayout()
        name = QLabel(sub["title"])
        name.setStyleSheet("font-size: 16px; font-weight: 700;")
        name.setWordWrap(True)
        counts = QLabel(f"{sub['task_completed']}/{sub['task_total']} done")
        counts.setObjectName("muted")
        header.addWidget(name)
        header.addWidget(counts)
        header.addStretch(1)
        add_task = QPushButton("+ Task")
        add_task.setObjectName("addButton")
        add_task.clicked.connect(lambda _c=False, s=sub: self._add_task(s))
        edit_btn = QPushButton("Edit")
        edit_btn.clicked.connect(lambda _c=False, s=sub: self._edit_subtopic(s))
        del_btn = QPushButton("Delete")
        del_btn.setObjectName("dangerButton")
        del_btn.clicked.connect(lambda _c=False, s=sub: self._delete_subtopic(s))
        header.addWidget(add_task)
        header.addWidget(edit_btn)
        header.addWidget(del_btn)
        layout.addLayout(header)

        if sub["description"]:
            d = QLabel(sub["description"])
            d.setWordWrap(True)
            d.setObjectName("muted")
            layout.addWidget(d)

        try:
            tasks = self.repo.list_tasks(sub["id"])
        except Exception as exc:
            log.exception("Failed to load tasks for subtopic %s", sub["id"])
            err = QLabel(f"Could not load tasks: {exc}")
            err.setObjectName("fieldError")
            layout.addWidget(err)
            return panel

        if not tasks:
            empty = QLabel("No tasks yet — press + Task to add a daywise task.")
            empty.setObjectName("muted")
            layout.addWidget(empty)
        for day, day_tasks in groupby(tasks, key=lambda t: t["task_date"]):
            heading = QLabel(_date_heading(day))
            heading.setStyleSheet("font-weight: 700; margin-top: 4px;")
            layout.addWidget(heading)
            for task in day_tasks:
                layout.addWidget(self._task_row(task))
        return panel

    def _task_row(self, task):
        row = QWidget()
        row.setStyleSheet("background: transparent;")
        layout = QHBoxLayout(row)
        layout.setContentsMargins(4, 2, 4, 2)
        layout.setSpacing(8)

        done = task["status"] == "completed"
        check = QCheckBox()
        check.setChecked(done)
        check.setToolTip("Mark as completed" if not done else "Mark as pending")
        check.toggled.connect(lambda checked, t=task, c=check: self._toggle_task(t, checked, c))

        text_box = QVBoxLayout()
        text_box.setSpacing(0)
        title = QLabel(task["title"])
        title.setWordWrap(True)
        if done:
            font = QFont(title.font())
            font.setStrikeOut(True)
            title.setFont(font)
        text_box.addWidget(title)
        if task["notes"]:
            notes = QLabel(task["notes"])
            notes.setWordWrap(True)
            notes.setObjectName("muted")
            text_box.addWidget(notes)
        status = QLabel("✓ Completed" if done else "○ Pending")
        status.setObjectName("muted")

        edit_btn = QPushButton("Edit")
        edit_btn.clicked.connect(lambda _c=False, t=task: self._edit_task(t))
        del_btn = QPushButton("Delete")
        del_btn.setObjectName("dangerButton")
        del_btn.clicked.connect(lambda _c=False, t=task: self._delete_task(t))

        layout.addWidget(check)
        layout.addLayout(text_box, 1)
        layout.addWidget(status)
        layout.addWidget(edit_btn)
        layout.addWidget(del_btn)
        return row

    # -- actions ----------------------------------------------------------------------
    def _guard(self, action, error_title, fn):
        try:
            fn()
        except Exception as exc:
            log.exception("%s failed", action)
            show_error(self, error_title, str(exc))
            return False
        return True

    def _toggle_task(self, task, completed, checkbox):
        try:
            self.repo.set_task_completed(task["id"], completed)
        except Exception as exc:
            log.exception("toggle task failed")
            checkbox.setChecked(not completed)  # revert UI to DB truth
            show_error(self, "Could not update task", str(exc))
            return
        self.refresh()

    def _add_subtopic(self):
        dlg = SubtopicDialog(self)
        if dlg.exec():
            title, desc = dlg.values()
            if self._guard("create_subtopic", "Could not add subtopic",
                           lambda: self.repo.create_subtopic(self.topic_id, title, desc)):
                self.refresh()

    def _edit_subtopic(self, sub):
        dlg = SubtopicDialog(self, subtopic=sub)
        if dlg.exec():
            title, desc = dlg.values()
            if self._guard("update_subtopic", "Could not update subtopic",
                           lambda: self.repo.update_subtopic(sub["id"], title, desc)):
                self.refresh()

    def _delete_subtopic(self, sub):
        msg = f"Delete subtopic '{sub['title']}'?"
        if sub["task_total"]:
            msg += f"\n\nThis also deletes its {sub['task_total']} task(s)."
        if confirm(self, "Delete subtopic", msg):
            if self._guard("delete_subtopic", "Could not delete subtopic",
                           lambda: self.repo.delete_subtopic(sub["id"])):
                self.refresh()

    def _edit_topic(self, topic):
        from path_tracker.dialogs import TopicDialog
        dlg = TopicDialog(self, topic=topic)
        if dlg.exec():
            cat, title, desc = dlg.values()
            if self._guard("update_topic", "Could not update topic",
                           lambda: self.repo.update_topic(topic["id"], title, desc, cat)):
                self.refresh()

    def _delete_topic(self, topic):
        counts = self.repo.topic_child_counts(topic["id"])
        msg = f"Delete topic '{topic['title']}'?"
        if counts["subtopics"] or counts["tasks"]:
            msg += (f"\n\nThis also deletes {counts['subtopics']} subtopic(s) "
                    f"and {counts['tasks']} task(s). This cannot be undone.")
        if confirm(self, "Delete topic", msg):
            if self._guard("delete_topic", "Could not delete topic",
                           lambda: self.repo.delete_topic(topic["id"])):
                self.topic_deleted.emit()

    def _add_task(self, sub):
        dlg = TaskDialog(self)
        if dlg.exec():
            title, day, notes = dlg.values()
            if self._guard("create_task", "Could not add task",
                           lambda: self.repo.create_task(sub["id"], title, day, notes)):
                self.refresh()

    def _edit_task(self, task):
        dlg = TaskDialog(self, task=task)
        if dlg.exec():
            title, day, notes = dlg.values()
            if self._guard("update_task", "Could not update task",
                           lambda: self.repo.update_task(task["id"], title, day, notes)):
                self.refresh()

    def _delete_task(self, task):
        if confirm(self, "Delete task", f"Delete task '{task['title']}'?"):
            if self._guard("delete_task", "Could not delete task",
                           lambda: self.repo.delete_task(task["id"])):
                self.refresh()
