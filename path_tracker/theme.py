"""Single source of colours + QSS theme (spec §5)."""

COLORS = {
    "bg": "#0F172A",
    "panel": "#1E293B",
    "panel_alt": "#16213A",
    "border": "#334155",
    "text": "#E2E8F0",
    "text_dim": "#94A3B8",
    "theoretical": "#818CF8",   # indigo
    "technical": "#2DD4BF",     # teal
    "soft_skills": "#FBBF24",   # amber
    "completed": "#34D399",
    "overdue": "#FB7185",
    "pending": "#94A3B8",
    "accent": "#38BDF8",
}

CATEGORY_COLORS = {
    "theoretical": COLORS["theoretical"],
    "technical": COLORS["technical"],
    "soft_skills": COLORS["soft_skills"],
}


def build_qss():
    c = COLORS
    return f"""
* {{ font-family: "Segoe UI", "Noto Sans", sans-serif; font-size: 14px; color: {c['text']}; }}
QMainWindow, QWidget {{ background: {c['bg']}; }}
#sidebar {{ background: {c['panel']}; border-right: 1px solid {c['border']}; }}
#sidebarTitle {{ font-size: 20px; font-weight: 700; color: {c['text']}; }}
#sidebarSub {{ font-size: 11px; color: {c['text_dim']}; }}
QPushButton#navButton {{
    background: transparent; border: none; border-radius: 8px; padding: 10px 14px;
    text-align: left; font-weight: 600; color: {c['text_dim']};
}}
QPushButton#navButton:hover {{ background: {c['panel_alt']}; color: {c['text']}; }}
QPushButton#navButton:checked {{ background: {c['accent']}; color: #082F49; }}
QPushButton {{
    background: {c['panel']}; border: 1px solid {c['border']}; border-radius: 8px;
    padding: 7px 14px; font-weight: 600;
}}
QPushButton:hover {{ border-color: {c['accent']}; }}
QPushButton#primaryButton {{ background: {c['accent']}; color: #082F49; border: none; }}
QPushButton#dangerButton:hover {{ border-color: {c['overdue']}; color: {c['overdue']}; }}
QPushButton#addButton {{
    background: transparent; border: 1px dashed {c['border']}; border-radius: 8px;
    color: {c['text_dim']}; font-size: 18px; padding: 4px 12px;
}}
QPushButton#addButton:hover {{ color: {c['text']}; border-color: {c['accent']}; }}
QFrame#panel {{ background: {c['panel']}; border: 1px solid {c['border']}; border-radius: 12px; }}
QFrame#topicCard {{ background: {c['panel']}; border: 1px solid {c['border']}; border-radius: 12px; }}
QFrame#topicCard:hover {{ border-color: {c['accent']}; }}
QFrame#columnPanel {{ background: {c['panel_alt']}; border: 1px solid {c['border']}; border-radius: 12px; }}
#pageTitle {{ font-size: 26px; font-weight: 700; }}
#sectionTitle {{ font-size: 17px; font-weight: 700; }}
#muted {{ color: {c['text_dim']}; font-size: 12px; }}
#kpiValue {{ font-size: 26px; font-weight: 800; }}
#kpiLabel {{ color: {c['text_dim']}; font-size: 12px; font-weight: 600; }}
QLineEdit, QTextEdit, QComboBox, QDateEdit {{
    background: {c['bg']}; border: 1px solid {c['border']}; border-radius: 8px; padding: 7px 10px;
}}
QLineEdit:focus, QTextEdit:focus, QComboBox:focus, QDateEdit:focus {{ border-color: {c['accent']}; }}
QComboBox QAbstractItemView {{ background: {c['panel']}; selection-background-color: {c['accent']}; }}
QProgressBar {{
    background: {c['bg']}; border: 1px solid {c['border']}; border-radius: 6px; height: 12px; text-align: center; font-size: 10px;
}}
QProgressBar::chunk {{ background: {c['completed']}; border-radius: 5px; }}
QCheckBox {{ spacing: 8px; }}
QCheckBox::indicator {{ width: 18px; height: 18px; border-radius: 5px; border: 1px solid {c['border']}; background: {c['bg']}; }}
QCheckBox::indicator:checked {{ background: {c['completed']}; border-color: {c['completed']}; }}
QScrollBar:vertical {{ background: transparent; width: 10px; margin: 2px; }}
QScrollBar::handle:vertical {{ background: {c['border']}; border-radius: 5px; min-height: 30px; }}
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical {{ height: 0; }}
QDialog {{ background: {c['panel']}; }}
#fieldError {{ color: {c['overdue']}; font-size: 12px; }}
#banner {{ background: #451A03; color: #FDE68A; border: 1px solid #B45309; border-radius: 8px; padding: 8px 12px; }}
QRadioButton::indicator {{ width: 16px; height: 16px; }}
QLabel {{ background: transparent; }}
QPushButton:disabled {{ background: {c['panel']}; color: {c['text_dim']}; border: 1px solid {c['border']}; }}
QPushButton#primaryButton:disabled {{ background: {c['panel']}; color: {c['text_dim']}; }}
"""
