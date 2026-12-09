"""Add/edit dialogs + confirm helpers. Validation lives here and in repository."""

import datetime as dt

from PySide6.QtCore import QDate, Qt
from PySide6.QtWidgets import (
    QComboBox, QDateEdit, QDialog, QDialogButtonBox, QFormLayout, QLineEdit,
    QMessageBox, QTextEdit, QVBoxLayout,
)

from path_tracker.repository import CATEGORIES, CATEGORY_LABELS


def confirm(parent, title, message):
    box = QMessageBox(parent)
    box.setIcon(QMessageBox.Warning)
    box.setWindowTitle(title)
    box.setText(message)
    box.setStandardButtons(QMessageBox.Yes | QMessageBox.No)
    box.setDefaultButton(QMessageBox.No)
    return box.exec() == QMessageBox.Yes


def show_error(parent, title, message):
    QMessageBox.critical(parent, title, message)


class _BaseDialog(QDialog):
    def __init__(self, parent, title):
        super().__init__(parent)
        self.setWindowTitle(title)
        self.setModal(True)
        self.setMinimumWidth(420)
        self._layout = QVBoxLayout(self)
        self._form = QFormLayout()
        self._layout.addLayout(self._form)
        self.error_label = None
        buttons = QDialogButtonBox(QDialogButtonBox.Save | QDialogButtonBox.Cancel)
        buttons.accepted.connect(self._try_accept)
        buttons.rejected.connect(self.reject)
        self._layout.addWidget(buttons)

    def _show_error(self, msg):
        if self.error_label is None:
            from PySide6.QtWidgets import QLabel
            self.error_label = QLabel(objectName="fieldError")
            self._layout.insertWidget(self._layout.count() - 1, self.error_label)
        self.error_label.setText(msg)

    def _try_accept(self):
        if self.validate():
            self.accept()

    def validate(self):
        return True


class TopicDialog(_BaseDialog):
    def __init__(self, parent, topic=None, category="technical"):
        super().__init__(parent, "Edit topic" if topic else "New topic")
        self.category_combo = QComboBox()
        for cat in CATEGORIES:
            self.category_combo.addItem(CATEGORY_LABELS[cat], cat)
        current = (topic or {}).get("category", category)
        self.category_combo.setCurrentIndex(CATEGORIES.index(current))
        self.title_edit = QLineEdit((topic or {}).get("title", ""))
        self.desc_edit = QTextEdit((topic or {}).get("description", ""))
        self.desc_edit.setFixedHeight(70)
        self._form.addRow("Category", self.category_combo)
        self._form.addRow("Title *", self.title_edit)
        self._form.addRow("Description", self.desc_edit)
        self.title_edit.setFocus()

    def validate(self):
        if not self.title_edit.text().strip():
            self._show_error("Title cannot be empty.")
            return False
        return True

    def values(self):
        return (self.category_combo.currentData(),
                self.title_edit.text().strip(),
                self.desc_edit.toPlainText().strip())


class SubtopicDialog(_BaseDialog):
    def __init__(self, parent, subtopic=None):
        super().__init__(parent, "Edit subtopic" if subtopic else "New subtopic")
        self.title_edit = QLineEdit((subtopic or {}).get("title", ""))
        self.desc_edit = QTextEdit((subtopic or {}).get("description", ""))
        self.desc_edit.setFixedHeight(60)
        self._form.addRow("Title *", self.title_edit)
        self._form.addRow("Description", self.desc_edit)
        self.title_edit.setFocus()

    def validate(self):
        if not self.title_edit.text().strip():
            self._show_error("Title cannot be empty.")
            return False
        return True

    def values(self):
        return self.title_edit.text().strip(), self.desc_edit.toPlainText().strip()


class TaskDialog(_BaseDialog):
    def __init__(self, parent, task=None, default_date=None):
        super().__init__(parent, "Edit task" if task else "New task")
        self.title_edit = QLineEdit((task or {}).get("title", ""))
        self.date_edit = QDateEdit(calendarPopup=True)
        day = (task or {}).get("task_date") or default_date or dt.date.today()
        self.date_edit.setDate(QDate(day.year, day.month, day.day))
        self.date_edit.setDisplayFormat("yyyy-MM-dd")
        self.notes_edit = QTextEdit((task or {}).get("notes", ""))
        self.notes_edit.setFixedHeight(60)
        self._form.addRow("Title *", self.title_edit)
        self._form.addRow("Date", self.date_edit)
        self._form.addRow("Notes", self.notes_edit)
        self.title_edit.setFocus()

    def validate(self):
        if not self.title_edit.text().strip():
            self._show_error("Title cannot be empty.")
            return False
        return True

    def values(self):
        d = self.date_edit.date()
        return (self.title_edit.text().strip(),
                dt.date(d.year(), d.month(), d.day()),
                self.notes_edit.toPlainText().strip())
