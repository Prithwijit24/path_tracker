"""Glossy light glass theme: elevated, dimensional blocks.

Design tokens live here. Panels are translucent white over a soft pastel
canvas; every control is pill-rounded; elevation comes from a real
QGraphicsDropShadowEffect helper. Category tints are set as a Qt property
(`cat`) so the QSS can give each block its own glass colour.
"""

from PySide6.QtGui import QColor
from PySide6.QtWidgets import QGraphicsDropShadowEffect

COLORS = {
    "bg": "#EEF3FB",
    "panel": "#FFFFFF",
    "panel_alt": "#F4F7FC",
    "track": "#E4EAF4",
    "border": "rgba(255,255,255,0.95)",
    "border_soft": "#D9E2F0",
    "border_strong": "#C9D3E4",
    "text": "#1D2433",
    "text_dim": "#7C8496",
    "theoretical": "#5A58D6",   # indigo (readable on glass)
    "technical": "#008D93",     # teal
    "soft_skills": "#B26700",   # amber
    "completed": "#209A55",
    "overdue": "#D6314B",
    "pending": "#7C8496",
    "accent": "#0071E3",
}

CATEGORY_COLORS = {
    "theoretical": COLORS["theoretical"],
    "technical": COLORS["technical"],
    "soft_skills": COLORS["soft_skills"],
}

# Glossy glass surface: bright at the top, translucent at the bottom.
GLASS = (
    "background: qlineargradient(x1:0,y1:0,x2:0,y2:1, "
    "stop:0 rgba(255,255,255,0.94), stop:1 rgba(255,255,255,0.72)); "
    "border: 1px solid rgba(255,255,255,0.98); "
    "border-top: 1px solid rgba(255,255,255,1); "
    "border-radius: 20px;"
)


def gloss_gradient(color):
    """Glossy fill: light sheen at the top, solid colour below."""
    return ("qlineargradient(x1:0,y1:0,x2:0,y2:1, "
            f"stop:0 rgba(255,255,255,0.85), stop:0.35 {color}, stop:1 {color})")


def elevate(widget, blur=18, y=5, alpha=42):
    """Attach a soft drop shadow: the '3D block' depth cue.

    Effects are per-widget and cheap enough for the ~20 elevated surfaces.
    Call once at construction, never on refresh (refresh rebuilds widgets).
    """
    effect = QGraphicsDropShadowEffect(widget)
    effect.setBlurRadius(blur)
    effect.setOffset(0, y)
    effect.setColor(QColor(38, 58, 100, alpha))
    widget.setGraphicsEffect(effect)
    return widget


def build_qss():
    c = COLORS
    return f"""
* {{ font-family: "SF Pro Text", "Inter", "Noto Sans", sans-serif; font-size: 14px; color: {c['text']}; }}
QLabel {{ background: transparent; }}

/* Pastel canvas: glass panels float over it */
QMainWindow, QWidget#appBackground {{
    background: qlineargradient(x1:0,y1:0,x2:1,y2:1,
        stop:0 #EAF1FC, stop:0.5 #F6F1FB, stop:1 #FDF2F4);
}}

/* Sidebar: translucent frosted strip */
#sidebar {{
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
        stop:0 rgba(255,255,255,0.82), stop:1 rgba(255,255,255,0.58));
    border-right: 1px solid rgba(255,255,255,0.95);
}}
#sidebarTitle {{ font-size: 20px; font-weight: 700; }}
#sidebarSub {{ font-size: 12px; color: {c['text_dim']}; }}

/* Elevated glass blocks */
QFrame#panel, QFrame#topicCard {{
    {GLASS}
}}
QFrame#topicCard:hover {{
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
        stop:0 rgba(255,255,255,1), stop:1 rgba(240,247,255,0.9));
    border: 1px solid rgba(120,180,255,0.55);
}}

/* Category columns get their own tinted glass */
QFrame#columnPanel {{
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
        stop:0 rgba(255,255,255,0.70), stop:1 rgba(255,255,255,0.45));
    border: 1px solid rgba(255,255,255,0.95);
    border-radius: 24px;
}}
QFrame#columnPanel[cat="theoretical"] {{
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
        stop:0 rgba(124,124,240,0.18), stop:1 rgba(255,255,255,0.55));
    border: 1px solid rgba(124,124,240,0.28);
    border-radius: 24px;
}}
QFrame#columnPanel[cat="technical"] {{
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
        stop:0 rgba(45,200,190,0.18), stop:1 rgba(255,255,255,0.55));
    border: 1px solid rgba(45,200,190,0.28);
    border-radius: 24px;
}}
QFrame#columnPanel[cat="soft_skills"] {{
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
        stop:0 rgba(250,185,70,0.20), stop:1 rgba(255,255,255,0.55));
    border: 1px solid rgba(250,185,70,0.30);
    border-radius: 24px;
}}

/* Every button pill-rounded */
QPushButton {{
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
        stop:0 rgba(255,255,255,0.98), stop:1 rgba(238,244,252,0.95));
    border: 1px solid rgba(190,205,228,0.85);
    border-radius: 18px;
    padding: 7px 16px;
    font-weight: 600;
    color: {c['text']};
}}
QPushButton:hover {{
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
        stop:0 rgba(255,255,255,1), stop:1 rgba(225,239,255,0.98));
    border-color: rgba(120,175,245,0.9);
}}
QPushButton#primaryButton {{
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
        stop:0 #6FC4FF, stop:1 #0071E3);
    color: #FFFFFF;
    border: 1px solid rgba(255,255,255,0.65);
}}
QPushButton#primaryButton:hover {{
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
        stop:0 #89D2FF, stop:1 #0A80F5);
}}
QPushButton#dangerButton {{ color: {c['overdue']}; }}
QPushButton#dangerButton:hover {{
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
        stop:0 rgba(255,255,255,1), stop:1 rgba(255,231,235,0.95));
    border-color: rgba(214,49,75,0.5);
}}
QPushButton#addButton {{
    background: rgba(255,255,255,0.62);
    border: 1px solid rgba(160,180,215,0.75);
    border-radius: 18px;
    font-size: 15px;
    padding: 4px 13px;
    color: {c['text_dim']};
}}
QPushButton#addButton:hover {{ color: {c['text']}; background: rgba(255,255,255,0.95); }}
QPushButton#navButton {{
    background: transparent; border: 1px solid transparent; border-radius: 18px;
    padding: 9px 13px; text-align: left; font-weight: 500; color: {c['text_dim']};
}}
QPushButton#navButton:hover {{ background: rgba(255,255,255,0.75); color: {c['text']}; }}
QPushButton#navButton:checked {{
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
        stop:0 rgba(255,255,255,1), stop:1 rgba(225,238,255,0.9));
    color: {c['text']}; font-weight: 700; border: 1px solid rgba(255,255,255,0.95);
}}
QPushButton#segmentButton {{
    background: rgba(255,255,255,0.52); border: 1px solid rgba(190,205,228,0.6);
    border-radius: 18px; padding: 6px 15px; font-weight: 600; color: {c['text_dim']};
}}
QPushButton#segmentButton:hover {{ background: rgba(255,255,255,0.9); color: {c['text']}; }}
QPushButton#segmentButton:checked {{
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
        stop:0 #6FC4FF, stop:1 #0071E3);
    color: #FFFFFF; border: 1px solid rgba(255,255,255,0.7);
}}

/* Inputs: soft glass wells */
QLineEdit, QTextEdit, QComboBox, QDateEdit {{
    background: rgba(255,255,255,0.92);
    border: 1px solid rgba(185,202,226,0.9);
    border-radius: 12px; padding: 6px 10px;
}}
QLineEdit:focus, QTextEdit:focus, QComboBox:focus, QDateEdit:focus {{ border-color: {c['accent']}; }}
QComboBox QAbstractItemView {{
    background: rgba(255,255,255,0.98); border-radius: 12px;
    selection-background-color: {c['accent']}; selection-color: #FFFFFF;
}}

/* Typography */
#pageTitle {{ font-size: 28px; font-weight: 700; }}
#sectionTitle {{ font-size: 15px; font-weight: 700; }}
#muted {{ color: {c['text_dim']}; font-size: 12px; }}
#kpiValue {{ font-size: 26px; font-weight: 700; }}
#kpiLabel {{ color: {c['text_dim']}; font-size: 11px; font-weight: 700; }}
#fieldError {{ color: {c['overdue']}; font-size: 12px; }}
#banner {{
    background: rgba(255,247,230,0.95); color: #8A5A00;
    border: 1px solid rgba(245,205,140,0.9); border-radius: 14px; padding: 8px 12px;
}}

/* Glossy progress + controls */
QProgressBar {{
    background: rgba(205,218,236,0.6); border: 1px solid rgba(255,255,255,0.8);
    border-radius: 7px; height: 10px; text-align: center; font-size: 10px; color: {c['text_dim']};
}}
QProgressBar::chunk {{ background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
    stop:0 #6FC4FF, stop:1 #0071E3); border-radius: 6px; margin: 1px; }}
QCheckBox {{ spacing: 8px; }}
QCheckBox::indicator {{
    width: 19px; height: 19px; border-radius: 7px;
    border: 1px solid rgba(170,190,220,0.95);
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1,
        stop:0 rgba(255,255,255,1), stop:1 rgba(232,240,252,1));
}}
QCheckBox::indicator:checked {{
    background: qlineargradient(x1:0,y1:0,x2:0,y2:1, stop:0 #6FC4FF, stop:1 #0071E3);
    border-color: rgba(255,255,255,0.9);
}}
QScrollBar:vertical {{ background: transparent; width: 9px; margin: 2px; }}
QScrollBar::handle:vertical {{
    background: rgba(180,198,225,0.75); border-radius: 5px; min-height: 30px;
}}
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical {{ height: 0; }}
QDialog {{ background: #F7F9FE; }}
QPushButton:disabled {{
    background: rgba(235,240,248,0.8); color: {c['text_dim']};
    border: 1px solid rgba(205,215,232,0.8);
}}
QPushButton#primaryButton:disabled {{
    background: rgba(205,218,236,0.75); color: {c['text_dim']};
    border: 1px solid rgba(205,215,232,0.8);
}}
QPushButton:focus {{ border-color: {c['accent']}; }}
"""
