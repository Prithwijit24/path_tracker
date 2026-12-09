"""Dashboard page: range toggle + KPI cards + charts (custom QPainter).

Counting rules (also shown in the UI footnote):
- Trend/completions count a task on the day you tick it complete.
- Workload/completion-% count tasks by their scheduled date.
"""

import datetime as dt
import logging
import math

from PySide6.QtCore import Qt
from PySide6.QtGui import QColor, QFont, QPainter, QPen
from PySide6.QtWidgets import (
    QButtonGroup, QDateEdit, QFrame, QHBoxLayout, QLabel, QProgressBar,
    QPushButton, QScrollArea, QSizePolicy, QVBoxLayout, QWidget,
)

from path_tracker.clock import format_hms
from path_tracker.repository import CATEGORIES, CATEGORY_LABELS, range_bounds
from path_tracker.theme import COLORS, CATEGORY_COLORS, elevate, gloss_gradient

log = logging.getLogger(__name__)

RANGES = ("daily", "weekly", "monthly", "yearly", "custom")
RANGE_LABELS = {
    "daily": "Daily", "weekly": "Weekly", "monthly": "Monthly",
    "yearly": "Yearly", "custom": "Custom",
}


def _fmt_day(d):
    return d.strftime("%d %b %Y")


def _fmt_duration(seconds):
    h, rem = divmod(int(seconds), 3600)
    m = rem // 60
    if h:
        return f"{h}h {m}m"
    if m:
        return f"{m}m {rem % 60}s"
    return f"{rem % 60}s"


def _aggregate_weekly(series, key):
    """Fold a long daily series (>62 points) into 7-day buckets for charting."""
    if len(series) <= 62:
        return [(s["date"].strftime("%d %b"), s[key]) for s in series]
    out = []
    for i in range(0, len(series), 7):
        chunk = series[i:i + 7]
        out.append((chunk[0]["date"].strftime("%d %b"), sum(c[key] for c in chunk)))
    return out


class BarChartWidget(QWidget):
    def __init__(self, color, parent=None):
        super().__init__(parent)
        self.color = color
        self.items = []
        self.setMinimumHeight(180)
        self.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Preferred)

    def set_data(self, items):
        self.items = items
        self.update()

    def paintEvent(self, event):
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        w, h = self.width(), self.height()
        bottom, top_pad = h - 28, 18
        plot_h = bottom - top_pad
        if not self.items or max(v for _, v in self.items) == 0:
            p.setPen(QColor(COLORS["text_dim"]))
            p.drawText(0, 0, w, h, Qt.AlignCenter, "No data in this range yet")
            p.end()
            return
        max_v = max(v for _, v in self.items)
        for frac in (0.25, 0.5, 0.75, 1.0):
            y = int(bottom - plot_h * frac)
            p.setPen(QPen(QColor(COLORS["track"]), 1))
            p.drawLine(0, y, w, y)
        p.setPen(QColor(COLORS["text_dim"]))
        p.drawText(0, 0, w, 16, Qt.AlignLeft, f"max {max_v:g}")
        n = len(self.items)
        slot = w / n
        bar_w = max(2, min(56, slot * 0.65))
        step = max(1, n // 8)
        p.setFont(QFont("Segoe UI", 9))
        for i, (label, value) in enumerate(self.items):
            x = i * slot + (slot - bar_w) / 2
            bh = plot_h * (value / max_v) if max_v else 0
            p.setBrush(QColor(self.color))
            p.setPen(Qt.NoPen)
            if bh > 0:
                p.drawRoundedRect(int(x), int(bottom - bh), int(bar_w), int(bh), 3, 3)
            p.setPen(QColor(COLORS["text_dim"]))
            if i % step == 0:
                p.drawText(int(i * slot), bottom + 4, int(slot * 2), 16,
                           Qt.AlignLeft, label)
        p.setPen(QPen(QColor(COLORS["border_soft"]), 1))
        p.drawLine(0, bottom, w, bottom)
        p.end()


class DonutWidget(QWidget):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.parts = []
        self.setMinimumSize(320, 190)

    def set_data(self, parts):
        self.parts = parts
        self.update()

    def paintEvent(self, event):
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        size = min(self.height(), 190)
        rect_x, rect_y = 10, (self.height() - size) // 2
        total = sum(v for _, v, _ in self.parts)
        p.setPen(Qt.NoPen)
        if total == 0:
            p.setBrush(QColor(COLORS["border_soft"]))
            p.drawEllipse(rect_x, rect_y, size, size)
            p.setPen(QColor(COLORS["text_dim"]))
            p.drawText(rect_x, rect_y, size, size, Qt.AlignCenter, "No\ncompletions")
            p.end()
            return
        start = 90 * 16
        for label, value, color in self.parts:
            span = int(360 * 16 * value / total)
            p.setBrush(QColor(color))
            p.drawPie(rect_x, rect_y, size, size, start, span)
            start += span
        p.setBrush(QColor(COLORS["panel"]))
        inset = int(size * 0.22)
        p.drawEllipse(rect_x + inset, rect_y + inset, size - 2 * inset, size - 2 * inset)
        p.setPen(QColor(COLORS["text"]))
        p.setFont(QFont("Segoe UI", 14, QFont.Bold))
        p.drawText(rect_x + inset, rect_y + inset, size - 2 * inset, size - 2 * inset,
                   Qt.AlignCenter, str(total))

        lx = rect_x + size + 24
        y = rect_y + 14
        p.setFont(QFont("Segoe UI", 12))
        for label, value, color in self.parts:
            p.setBrush(QColor(color))
            p.setPen(Qt.NoPen)
            p.drawEllipse(lx, y + 4, 12, 12)
            pct = round(100 * value / total) if total else 0
            p.setPen(QColor(COLORS["text"]))
            p.drawText(lx + 20, y, 220, 20, Qt.AlignLeft, f"{label}: {value} ({pct}%)")
            y += 30
        p.end()


class HeatmapWidget(QWidget):
    """Year view: weeks x weekdays grid of daily focused seconds."""

    def __init__(self, parent=None):
        super().__init__(parent)
        self.data = {}
        self.setMinimumHeight(180)

    def set_data(self, data):
        self.data = data
        self.update()

    def paintEvent(self, event):
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        if not self.data:
            p.setPen(QColor(COLORS["text_dim"]))
            p.drawText(0, 0, self.width(), self.height(), Qt.AlignCenter,
                       "No data in this range yet")
            p.end()
            return
        days = sorted(self.data)
        first = days[0] - dt.timedelta(days=days[0].weekday())
        weeks = (days[-1] - first).days // 7 + 1
        max_v = max(self.data.values()) or 1
        cell = max(8, min(16, (self.width() - 60) // max(weeks, 1) - 2))
        base = QColor(COLORS["border_soft"])
        p.setFont(QFont("Segoe UI", 9))
        for day in days:
            delta = (day - first).days
            x = 40 + (delta // 7) * (cell + 2)
            y = 24 + (delta % 7) * (cell + 2)
            intensity = self.data[day] / max_v
            col = QColor(0, 113, 227)
            if self.data[day]:
                col.setAlpha(int(35 + 200 * intensity))
            p.setBrush(col if self.data[day] else base)
            p.setPen(Qt.NoPen)
            p.drawRoundedRect(x, y, cell, cell, 3, 3)
        p.setPen(QColor(COLORS["text_dim"]))
        for i, name in enumerate(("Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun")):
            p.drawText(0, 24 + i * (cell + 2) + cell - 2, 34, 16, Qt.AlignLeft, name)
        for w in range(0, weeks, 4):
            month = (first + dt.timedelta(weeks=w)).strftime("%b")
            p.drawText(40 + w * (cell + 2), 4, 40, 16, Qt.AlignLeft, month)
        p.setPen(QColor(COLORS["text_dim"]))
        p.drawText(0, 24 + 7 * (cell + 2) + 4, 400, 16, Qt.AlignLeft,
                   "Darker blue = more focused time that day")
        p.end()


def _panel(title):
    frame = QFrame(objectName="panel")
    elevate(frame, blur=16, y=5, alpha=38)
    layout = QVBoxLayout(frame)
    layout.setContentsMargins(16, 12, 16, 12)
    label = QLabel(title)
    label.setObjectName("sectionTitle")
    layout.addWidget(label)
    return frame, layout


class DashboardPage(QWidget):
    def __init__(self, repo, parent=None):
        super().__init__(parent)
        self.repo = repo
        self._range = "weekly"

        root = QVBoxLayout(self)
        root.setContentsMargins(20, 16, 20, 16)
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QFrame.NoFrame)
        host = QWidget()
        self._content = QVBoxLayout(host)
        self._content.setSpacing(14)
        scroll.setWidget(host)
        root.addWidget(scroll)

        self._content.addWidget(self._build_header())

    # -- header / toggle -------------------------------------------------------------
    def _build_header(self):
        box = QFrame(objectName="panel")
        elevate(box, blur=22, y=7, alpha=48)
        layout = QVBoxLayout(box)
        layout.setContentsMargins(16, 12, 16, 12)
        title = QLabel("Dashboard")
        title.setObjectName("pageTitle")
        layout.addWidget(title)
        separator = QFrame()
        separator.setFrameShape(QFrame.HLine)
        separator.setStyleSheet(
            f"color: {COLORS['border']}; background-color: {COLORS['border']}; "
            "max-height: 1px; border: none;")
        layout.addWidget(separator)

        row = QHBoxLayout()
        self._group = QButtonGroup(self)
        self._group.setExclusive(True)
        for kind in RANGES:
            btn = QPushButton(RANGE_LABELS[kind])
            btn.setObjectName("segmentButton")
            btn.setCheckable(True)
            btn.setChecked(kind == self._range)
            btn.clicked.connect(lambda _checked=False, k=kind: self._on_range_changed(k))
            self._group.addButton(btn)
            row.addWidget(btn)
        self._custom_start = QDateEdit(calendarPopup=True)
        self._custom_end = QDateEdit(calendarPopup=True)
        today = dt.date.today()
        self._custom_start.setDate(today - dt.timedelta(days=6))
        self._custom_end.setDate(today)
        for w in (self._custom_start, self._custom_end):
            w.setDisplayFormat("yyyy-MM-dd")
        self._apply_custom = QPushButton("Apply custom range")
        self._apply_custom.setObjectName("primaryButton")
        self._apply_custom.clicked.connect(self.refresh)
        for w in (self._custom_start, self._custom_end, self._apply_custom):
            w.setEnabled(False)
            row.addWidget(w)
        row.addStretch(1)
        layout.addLayout(row)

        self._range_label = QLabel(objectName="muted")
        self._error_label = QLabel(objectName="fieldError")
        self._error_label.setWordWrap(True)
        self._error_label.hide()
        layout.addWidget(self._range_label)
        layout.addWidget(self._error_label)
        self._header_box = box
        return box

    def _on_range_changed(self, kind):
        self._range = kind
        custom = kind == "custom"
        for w in (self._custom_start, self._custom_end, self._apply_custom):
            w.setEnabled(custom)
        if not custom:
            self.refresh()

    def _bounds(self):
        if self._range == "custom":
            s = self._custom_start.date()
            e = self._custom_end.date()
            return range_bounds(
                "custom",
                start=dt.date(s.year(), s.month(), s.day()),
                end=dt.date(e.year(), e.month(), e.day()),
            )
        return range_bounds(self._range)

    # -- refresh -----------------------------------------------------------------------
    def refresh(self):
        # drop everything below the header, keep header (toggle) intact
        while self._content.count() > 1:
            item = self._content.takeAt(1)
            if item.widget() is not None:
                item.widget().deleteLater()
            elif item.layout() is not None:
                from path_tracker.board import clear_layout
                clear_layout(item.layout())

        try:
            start, end = self._bounds()
            stats = self.repo.dashboard_stats(start, end)
        except Exception as exc:
            log.exception("Dashboard refresh failed")
            self._error_label.setText(
                f"Could not load dashboard data ({exc}). The board still works — "
                "please retry, or check logs/app.log.")
            self._error_label.show()
            return
        self._error_label.hide()
        self._range_label.setText(
            f"Showing {RANGE_LABELS[self._range]}: {_fmt_day(start)} → {_fmt_day(end)}"
            + ("  (Weekly = last 7 days)" if self._range == "weekly" else "")
        )
        self._content.addLayout(self._kpi_row(stats))
        self._content.addLayout(self._trend_row(stats))
        self._content.addWidget(self._category_panel(stats))
        self._content.addWidget(self._topic_progress_panel(stats))
        self._content.addLayout(self._lists_row(stats))
        note = QLabel(
            "How to read: focussed time = app-open time (pause the sidebar clock "
            "when away) · trend counts a task on the day you tick it complete · "
            "completion % counts tasks by scheduled date."
        )
        note.setObjectName("muted")
        note.setWordWrap(True)
        self._content.addWidget(note)
        self._content.addStretch(1)

    def _kpi_row(self, stats):
        k = stats["kpis"]
        cards = [
            ("FOCUSED TIME", _fmt_duration(k["total_seconds"]), format_hms(k["total_seconds"])),
            ("COMPLETION", f"{k['completion_pct']:.0f}%",
             f"{k['completed_scheduled']}/{k['tasks_scheduled']} scheduled done"),
            ("COMPLETED", str(k["completions_in_range"]), "ticked in this range"),
            ("STREAK", f"{k['streak_days']} day(s)", "days with ≥1 completion"),
            ("OVERDUE", str(k["overdue_count"]), "pending past due date"),
        ]
        row = QHBoxLayout()
        for label, value, sub in cards:
            frame = QFrame(objectName="panel")
            frame.setToolTip(sub)
            elevate(frame, blur=14, y=4, alpha=36)
            lay = QVBoxLayout(frame)
            lay.setContentsMargins(14, 10, 14, 10)
            l1 = QLabel(label); l1.setObjectName("kpiLabel")
            l2 = QLabel(value); l2.setObjectName("kpiValue")
            l2.setToolTip(sub if label == "FOCUSED TIME" else "")
            l3 = QLabel(sub); l3.setObjectName("muted")
            lay.addWidget(l1); lay.addWidget(l2); lay.addWidget(l3)
            row.addWidget(frame, 1)
        return row

    def _trend_row(self, stats):
        row = QHBoxLayout()
        frame, lay = _panel("Tasks completed (by day ticked)")
        chart = BarChartWidget(COLORS["completed"])
        chart.set_data(_aggregate_weekly(stats["time_series"], "completed"))
        lay.addWidget(chart)
        row.addWidget(frame, 1)

        if self._range == "yearly":
            frame2, lay2 = _panel("Focused time — year heatmap")
            heat = HeatmapWidget()
            heat.set_data({s["date"]: s["seconds"] for s in stats["time_series"]})
            lay2.addWidget(heat)
        else:
            frame2, lay2 = _panel("Focused time per day")
            chart2 = BarChartWidget(COLORS["accent"])
            chart2.set_data([
                (s["date"].strftime("%d %b"), round(s["seconds"] / 3600, 2))
                for s in stats["time_series"]
            ])
            chart2.setToolTip("Hours of app-open time per day")
            lay2.addWidget(chart2)
        row.addWidget(frame2, 1)
        return row

    def _category_panel(self, stats):
        frame, lay = _panel("By category — completions in range")
        donut = DonutWidget()
        donut.set_data([
            (CATEGORY_LABELS[c["category"]], c["completions"],
             CATEGORY_COLORS[c["category"]])
            for c in stats["category_stats"]
        ])
        lay.addWidget(donut)
        for c in stats["category_stats"]:
            row = QHBoxLayout()
            name = QLabel(f"● {CATEGORY_LABELS[c['category']]} "
                          f"— {c['completed_scheduled']}/{c['scheduled']} "
                          f"scheduled done ({c['pct']:.0f}%)")
            name.setStyleSheet(f"color: {CATEGORY_COLORS[c['category']]}; font-weight: 600;")
            bar = QProgressBar()
            bar.setStyleSheet(
                f"QProgressBar::chunk {{ background: {gloss_gradient(CATEGORY_COLORS[c['category']])}; border-radius: 6px; margin: 1px; }}")
            bar.setRange(0, 100)
            bar.setValue(int(round(c["pct"])))
            bar.setFormat("")
            bar.setFixedHeight(8)
            row.addWidget(name)
            row.addWidget(bar, 1)
            lay.addLayout(row)
        return frame

    def _topic_progress_panel(self, stats):
        frame, lay = _panel("Topic progress in range (by scheduled date)")
        if not stats["topic_progress"]:
            empty = QLabel("No tasks scheduled in this range yet.")
            empty.setObjectName("muted")
            lay.addWidget(empty)
            return frame
        for tp in stats["topic_progress"]:
            row = QHBoxLayout()
            name = QLabel(f"● {tp['title']}  ({tp['completed_scheduled']}/{tp['scheduled']})")
            name.setStyleSheet(f"color: {CATEGORY_COLORS[tp['category']]}; font-weight: 600;")
            bar = QProgressBar()
            bar.setStyleSheet(
                f"QProgressBar::chunk {{ background: {gloss_gradient(CATEGORY_COLORS[tp['category']])}; border-radius: 6px; margin: 1px; }}")
            bar.setRange(0, 100)
            bar.setValue(int(round(tp["pct"])))
            bar.setFixedHeight(8)
            row.addWidget(name)
            row.addWidget(bar, 1)
            lay.addLayout(row)
        return frame

    def _task_list_panel(self, title, tasks, empty_text):
        frame, lay = _panel(title)
        if not tasks:
            empty = QLabel(empty_text)
            empty.setObjectName("muted")
            lay.addWidget(empty)
            return frame
        for t in tasks[:20]:
            mark = "✓" if t["status"] == "completed" else "○"
            label = QLabel(f"{mark} {t['title']}  ·  {_fmt_day(t['task_date'])}"
                           f"  ·  {t['subtopic_title']} ({t['topic_title']})")
            label.setWordWrap(True)
            lay.addWidget(label)
        if len(tasks) > 20:
            more = QLabel(f"… and {len(tasks) - 20} more")
            more.setObjectName("muted")
            lay.addWidget(more)
        return frame

    def _lists_row(self, stats):
        row = QHBoxLayout()
        row.addWidget(self._task_list_panel(
            "Today's tasks", stats["today_tasks"], "Nothing scheduled for today."))
        overdue_panel = self._task_list_panel(
            "Overdue (pending, past date)", stats["overdue_tasks"],
            "Nothing overdue. Nice.")
        row.addWidget(overdue_panel)
        return row
