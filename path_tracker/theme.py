"""Single source of colours + QSS theme.

Light, minimal system (Apple-inspired): #F5F5F7 canvas, white surfaces,
hairline borders, system-blue accent. Category/status colours are darkened
variants of system colours so they stay readable on white.
"""

COLORS = {
    "bg": "#F5F5F7",
    "panel": "#FFFFFF",
    "panel_alt": "#F5F5F7",
    "track": "#E8E8ED",
    "border": "#E1E1E6",
    "border_strong": "#C7C7CC",
    "text": "#1D1D1F",
    "text_dim": "#86868B",
    "theoretical": "#5856D6",   # system indigo, darkened for white
    "technical": "#008C99",     # teal, darkened for white
    "soft_skills": "#B25E00",   # orange, darkened for white
    "completed": "#248A3D",
    "overdue": "#D70015",
    "pending": "#86868B",
    "accent": "#0071E3",        # system blue
}

CATEGORY_COLORS = {
    "theoretical": COLORS["theoretical"],
    "technical": COLORS["technical"],
    "soft_skills": COLORS["soft_skills"],
}


def build_qss():
    c = COLORS
    return f"""
* {{ font-family: "SF Pro Text", "Inter", "Noto Sans", sans-serif; font-size: 14px; color: {c['text']}; }}
QMainWindow, QWidget {{ background: {c['bg']}; }}
#sidebar {{ background: {c['panel']}; border-right: 1px solid {c['border']}; }}
#sidebarTitle {{ font-size: 20px; font-weight: 700; color: {c['text']}; }}
#sidebarSub {{ font-size: 12px; color: {c['text_dim']}; }}
QPushButton#navButton {{
    background: transparent; border: none; border-radius: 10px; padding: 9px 12px;
    text-align: left; font-weight: 500; color: {c['text_dim']};
}}
QPushButton#navButton:hover {{ background: {c['track']}; color: {c['text']}; }}
QPushButton#navButton:checked {{ background: {c['track']}; color: {c['text']}; font-weight: 600; }}
QPushButton {{
    background: {c['panel']}; border: 1px solid {c['border_strong']}; border-radius: 980px;
    padding: 6px 14px; font-weight: 500; color: {c['text']};
}}
QPushButton:hover {{ background: {c['bg']}; }}
QPushButton#primaryButton {{ background: {c['accent']}; color: #FFFFFF; border: 1px solid {c['accent']}; }}
QPushButton#primaryButton:hover {{ background: #0077ED; }}
QPushButton#dangerButton {{ color: {c['overdue']}; }}
QPushButton#dangerButton:hover {{ background: #FDF0F1; border-color: {c['overdue']}; }}
QPushButton#addButton {{
    background: transparent; border: 1px solid {c['border_strong']}; border-radius: 980px;
    color: {c['text_dim']}; font-size: 16px; padding: 3px 12px;
}}
QPushButton#addButton:hover {{ color: {c['text']}; background: {c['panel']}; }}
QPushButton#segmentButton {{
    background: {c['track']}; border: 1px solid {c['track']}; border-radius: 980px;
    padding: 5px 14px; font-weight: 500; color: {c['text_dim']};
}}
QPushButton#segmentButton:hover {{ background: {c['track']}; color: {c['text']}; }}
QPushButton#segmentButton:checked {{ background: {c['panel']}; color: {c['text']}; font-weight: 600; border: 1px solid {c['border']}; }}
QFrame#panel {{ background: {c['panel']}; border: 1px solid {c['border']}; border-radius: 16px; }}
QFrame#topicCard {{ background: {c['panel']}; border: 1px solid {c['border']}; border-radius: 16px; }}
QFrame#topicCard:hover {{ border-color: {c['border_strong']}; }}
QFrame#columnPanel {{ background: transparent; border: none; }}
#pageTitle {{ font-size: 28px; font-weight: 700; }}
#sectionTitle {{ font-size: 15px; font-weight: 600; }}
#muted {{ color: {c['text_dim']}; font-size: 12px; }}
#kpiValue {{ font-size: 26px; font-weight: 700; }}
#kpiLabel {{ color: {c['text_dim']}; font-size: 11px; font-weight: 600; }}
QLineEdit, QTextEdit, QComboBox, QDateEdit {{
    background: {c['panel']}; border: 1px solid {c['border_strong']}; border-radius: 10px; padding: 6px 10px;
}}
QLineEdit:focus, QTextEdit:focus, QComboBox:focus, QDateEdit:focus {{ border-color: {c['accent']}; }}
QComboBox QAbstractItemView {{ background: {c['panel']}; selection-background-color: {c['accent']}; selection-color: #FFFFFF; }}
QProgressBar {{
    background: {c['track']}; border: none; border-radius: 6px; height: 8px; text-align: center; font-size: 10px; color: {c['text_dim']};
}}
QProgressBar::chunk {{ background: {c['accent']}; border-radius: 4px; }}
QCheckBox {{ spacing: 8px; }}
QCheckBox::indicator {{ width: 18px; height: 18px; border-radius: 6px; border: 1px solid {c['border_strong']}; background: {c['panel']}; }}
QCheckBox::indicator:checked {{ background: {c['accent']}; border-color: {c['accent']}; }}
QScrollBar:vertical {{ background: transparent; width: 8px; margin: 2px; }}
QScrollBar::handle:vertical {{ background: {c['border_strong']}; border-radius: 4px; min-height: 30px; }}
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical {{ height: 0; }}
QDialog {{ background: {c['panel']}; }}
#fieldError {{ color: {c['overdue']}; font-size: 12px; }}
#banner {{ background: #FFF4E5; color: #7A4A00; border: 1px solid #F5D9AE; border-radius: 12px; padding: 8px 12px; }}
QLabel {{ background: transparent; }}
QPushButton:disabled {{ background: {c['track']}; color: {c['text_dim']}; border: 1px solid {c['track']}; }}
QPushButton#primaryButton:disabled {{ background: {c['track']}; color: {c['text_dim']}; border: 1px solid {c['track']}; }}
QPushButton:focus {{ border-color: {c['accent']}; }}
"""
