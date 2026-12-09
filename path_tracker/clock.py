"""Elapsed-time tracking (pure, testable) + analog clock widget.

Clock semantics (spec §1.2): elapsed app-open time, resumes today's total,
Pause button, midnight rollover splits seconds across both days,
backwards system-clock jumps clamp to zero.
"""

import datetime as dt
import math

from PySide6.QtCore import Qt, QTimer
from PySide6.QtGui import QColor, QPainter, QPen, QRadialGradient
from PySide6.QtWidgets import QWidget

from path_tracker.theme import COLORS


class UsageTracker:
    def __init__(self, on_flush=None, start=None, today_seconds=0):
        self.on_flush = on_flush
        self.paused = False
        self._last = start or dt.datetime.now()
        self._start_date = self._last.date()
        self._initial_today = int(today_seconds)
        self._elapsed = {}    # date -> seconds ticked in this run (unflushed/flushed)
        self._unflushed = {}  # date -> seconds not yet handed to on_flush

    # -- ticking ---------------------------------------------------------------
    def advance(self, now):
        """Advance to `now`; returns seconds applied (0 while paused/backwards)."""
        if self.paused:
            self._last = now
            return 0
        delta = int((now - self._last).total_seconds())
        if delta <= 0:
            self._last = now
            return 0
        cursor, remaining = self._last, delta
        while remaining > 0:
            midnight = dt.datetime.combine(cursor.date() + dt.timedelta(days=1), dt.time.min)
            take = min(remaining, int((midnight - cursor).total_seconds()))
            day = cursor.date()
            self._elapsed[day] = self._elapsed.get(day, 0) + take
            self._unflushed[day] = self._unflushed.get(day, 0) + take
            cursor += dt.timedelta(seconds=take)
            remaining -= take
        self._last = now
        return delta

    def pause(self):
        self.paused = True

    def resume(self, now=None):
        self.paused = False
        self._last = now or dt.datetime.now()

    # -- persistence -------------------------------------------------------------
    def flush(self):
        """Hand unflushed seconds to on_flush(day, seconds); returns the dict."""
        pending, self._unflushed = self._unflushed, {}
        if self.on_flush:
            for day, seconds in pending.items():
                self.on_flush(day, seconds)
        return pending

    # -- display -------------------------------------------------------------------
    def current_date(self):
        return self._last.date()

    def display_seconds(self, day=None):
        day = day or self.current_date()
        base = self._initial_today if day == self._start_date else 0
        return base + self._elapsed.get(day, 0)


def format_hms(total_seconds):
    total_seconds = max(0, int(total_seconds))
    h, rem = divmod(total_seconds, 3600)
    m, s = divmod(rem, 60)
    return f"{h:02d}:{m:02d}:{s:02d}"


class AnalogClock(QWidget):
    """Ticking analog face: second hand ticks each second, minute/hour hands
    derive from today's *total* elapsed seconds. Digital label lives beside it."""

    def __init__(self, parent=None):
        super().__init__(parent)
        self._total = 0
        self.setFixedSize(168, 168)
        self._timer = QTimer(self)
        self._timer.setInterval(1000)
        self._timer.start()

    def set_seconds(self, total):
        self._total = max(0, int(total))
        self.update()

    def sizeHint(self):
        return self.minimumSize()

    def paintEvent(self, event):
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        cx = cy = self.width() / 2
        r = min(self.width(), self.height()) / 2 - 6

        face = QRadialGradient(cx - r * 0.3, cy - r * 0.35, r * 1.5, cx, cy, r)
        face.setColorAt(0, QColor("#FFFFFF"))
        face.setColorAt(1, QColor("#E7EEF9"))
        p.setBrush(face)
        p.setPen(QPen(QColor(255, 255, 255, 235), 2))
        p.drawEllipse(int(cx - r), int(cy - r), int(2 * r), int(2 * r))

        for i in range(60):
            ang = math.radians(i * 6 - 90)
            major = i % 5 == 0
            inner = r - (14 if major else 8)
            pen = QPen(QColor(COLORS["text_dim"] if major else COLORS["border_strong"]),
                       3 if major else 1)
            p.setPen(pen)
            p.drawLine(int(cx + inner * math.cos(ang)), int(cy + inner * math.sin(ang)),
                       int(cx + (r - 3) * math.cos(ang)), int(cy + (r - 3) * math.sin(ang)))

        def hand(frac, length, color, width):
            ang = math.radians(frac * 360 - 90)
            p.setPen(QPen(QColor(color), width))
            p.drawLine(int(cx), int(cy),
                       int(cx + length * math.cos(ang)), int(cy + length * math.sin(ang)))

        total = self._total
        hand((total % 43200) / 43200, r * 0.5, COLORS["text"], 5)          # hour
        hand(((total // 60) % 60) / 60 + (total % 60) / 3600, r * 0.72, COLORS["text"], 3)  # minute
        hand((total % 60) / 60, r * 0.84, COLORS["accent"], 2)             # second (ticking)
        p.setBrush(QColor(COLORS["accent"]))
        p.setPen(Qt.NoPen)
        p.drawEllipse(int(cx - 5), int(cy - 5), 10, 10)
        p.end()
