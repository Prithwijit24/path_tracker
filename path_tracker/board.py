"""Board page: three vertical category columns of topic cards."""

import logging

from PySide6.QtCore import Qt, Signal
from PySide6.QtWidgets import (
    QFrame, QHBoxLayout, QLabel, QProgressBar, QPushButton, QScrollArea,
    QVBoxLayout, QWidget,
)

from path_tracker.dialogs import TopicDialog, confirm, show_error
from path_tracker.repository import CATEGORIES, CATEGORY_LABELS
from path_tracker.theme import CATEGORY_COLORS, elevate, gloss_gradient

log = logging.getLogger(__name__)


def clear_layout(layout):
    while layout.count():
        item = layout.takeAt(0)
        widget = item.widget()
        if widget is not None:
            widget.deleteLater()
        elif item.layout() is not None:
            clear_layout(item.layout())


class TopicCard(QFrame):
    open_requested = Signal(str)
    edit_requested = Signal(dict)
    delete_requested = Signal(dict)

    def __init__(self, topic, parent=None):
        super().__init__(parent)
        self.topic = topic
        self.setObjectName("topicCard")
        self.setCursor(Qt.PointingHandCursor)
        elevate(self, blur=16, y=4, alpha=38)
        color = CATEGORY_COLORS[topic["category"]]

        layout = QVBoxLayout(self)
        layout.setContentsMargins(14, 12, 14, 12)
        layout.setSpacing(6)

        title = QLabel(topic["title"])
        title.setWordWrap(True)
        title.setStyleSheet("font-size: 16px; font-weight: 700;")
        chip = QLabel(f"● {CATEGORY_LABELS[topic['category']]}")
        chip.setStyleSheet(f"color: {color}; font-size: 11px; font-weight: 700;")

        total, done = topic["task_total"], topic["task_completed"]
        counts = QLabel(
            f"{topic['subtopic_count']} subtopic(s) · {done}/{total} tasks done"
            if total else f"{topic['subtopic_count']} subtopic(s) · no tasks yet"
        )
        counts.setObjectName("muted")
        bar = QProgressBar()
        bar.setStyleSheet(
            f"QProgressBar::chunk {{ background: {gloss_gradient(color)}; border-radius: 6px; margin: 1px; }}")
        bar.setRange(0, 100)
        bar.setValue(round(100 * done / total) if total else 0)
        bar.setFormat("")
        bar.setFixedHeight(10)

        buttons = QHBoxLayout()
        open_btn = QPushButton("Open →")
        open_btn.setObjectName("primaryButton")
        open_btn.clicked.connect(lambda: self.open_requested.emit(topic["id"]))
        edit_btn = QPushButton("Edit")
        edit_btn.clicked.connect(lambda: self.edit_requested.emit(topic))
        del_btn = QPushButton("Delete")
        del_btn.setObjectName("dangerButton")
        del_btn.clicked.connect(lambda: self.delete_requested.emit(topic))
        buttons.addWidget(open_btn)
        buttons.addWidget(edit_btn)
        buttons.addWidget(del_btn)
        buttons.addStretch(1)

        layout.addWidget(title)
        layout.addWidget(chip)
        layout.addWidget(counts)
        layout.addWidget(bar)
        layout.addLayout(buttons)

    def mouseDoubleClickEvent(self, event):
        self.open_requested.emit(self.topic["id"])
        super().mouseDoubleClickEvent(event)


class BoardPage(QWidget):
    topic_opened = Signal(str)

    def __init__(self, repo, parent=None):
        super().__init__(parent)
        self.repo = repo
        self._columns = {}  # category -> container layout
        root = QVBoxLayout(self)
        root.setContentsMargins(20, 16, 20, 16)
        root.setSpacing(12)

        heading = QLabel("Board")
        heading.setObjectName("pageTitle")
        root.addWidget(heading)
        hint = QLabel(
            "Three learning tracks. Press + to add a topic, double-click a card "
            "(or Open →) to add subtopics and daywise tasks inside it."
        )
        hint.setObjectName("muted")
        hint.setWordWrap(True)
        root.addWidget(hint)

        columns_row = QHBoxLayout()
        columns_row.setSpacing(14)
        for cat in CATEGORIES:
            frame = QFrame(objectName="columnPanel")
            frame.setProperty("cat", cat)
            elevate(frame, blur=22, y=7, alpha=46)
            col = QVBoxLayout(frame)
            col.setContentsMargins(12, 10, 12, 12)
            col.setSpacing(8)

            header = QHBoxLayout()
            color = CATEGORY_COLORS[cat]
            label = QLabel(f"● {CATEGORY_LABELS[cat]}")
            label.setStyleSheet(f"font-size: 17px; font-weight: 800; color: {color};")
            add_btn = QPushButton("+")
            add_btn.setObjectName("addButton")
            add_btn.setToolTip(f"Add a {CATEGORY_LABELS[cat]} topic")
            add_btn.clicked.connect(lambda _checked=False, c=cat: self._add_topic(c))
            header.addWidget(label)
            header.addStretch(1)
            header.addWidget(add_btn)
            col.addLayout(header)

            scroll = QScrollArea()
            scroll.setWidgetResizable(True)
            scroll.setFrameShape(QFrame.NoFrame)
            container = QWidget()
            container_layout = QVBoxLayout(container)
            container_layout.setContentsMargins(0, 0, 0, 0)
            container_layout.setSpacing(10)
            container_layout.addStretch(1)
            scroll.setWidget(container)
            col.addWidget(scroll, 1)
            self._columns[cat] = container_layout
            columns_row.addWidget(frame, 1)
        root.addLayout(columns_row, 1)
        self.refresh()

    # -- data ---------------------------------------------------------------------
    def refresh(self):
        try:
            topics = self.repo.list_topics()
        except Exception:
            log.exception("Failed to load topics for board")
            topics = []
        by_cat = {c: [t for t in topics if t["category"] == c] for c in CATEGORIES}
        for cat, layout in self._columns.items():
            clear_layout(layout)
            if not by_cat[cat]:
                empty = QLabel("No topics yet.\nPress + above to add one.")
                empty.setObjectName("muted")
                empty.setAlignment(Qt.AlignCenter)
                layout.addWidget(empty)
            for topic in by_cat[cat]:
                card = TopicCard(topic, self)
                card.open_requested.connect(self.topic_opened)
                card.edit_requested.connect(self._edit_topic)
                card.delete_requested.connect(self._delete_topic)
                layout.addWidget(card)
            layout.addStretch(1)

    # -- actions --------------------------------------------------------------------
    def _add_topic(self, category):
        dlg = TopicDialog(self, category=category)
        if dlg.exec():
            cat, title, desc = dlg.values()
            try:
                self.repo.create_topic(cat, title, desc)
            except Exception as exc:
                log.exception("create_topic failed")
                show_error(self, "Could not add topic", str(exc))
                return
            self.refresh()

    def _edit_topic(self, topic):
        dlg = TopicDialog(self, topic=topic)
        if dlg.exec():
            cat, title, desc = dlg.values()
            try:
                self.repo.update_topic(topic["id"], title, desc, cat)
            except Exception as exc:
                log.exception("update_topic failed")
                show_error(self, "Could not update topic", str(exc))
                return
            self.refresh()

    def _delete_topic(self, topic):
        try:
            counts = self.repo.topic_child_counts(topic["id"])
        except Exception as exc:
            show_error(self, "Could not delete topic", str(exc))
            return
        msg = f"Delete topic '{topic['title']}'?"
        if counts["subtopics"] or counts["tasks"]:
            msg += (f"\n\nThis also deletes {counts['subtopics']} subtopic(s) "
                    f"and {counts['tasks']} task(s). This cannot be undone.")
        if confirm(self, "Delete topic", msg):
            try:
                self.repo.delete_topic(topic["id"])
            except Exception as exc:
                log.exception("delete_topic failed")
                show_error(self, "Could not delete topic", str(exc))
                return
            self.refresh()
