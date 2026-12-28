//! Black terminal theme: semantic palette for the TUI.

use ratatui::style::{Color, Modifier, Style};

pub fn bg() -> Color { Color::Rgb(10, 12, 16) }
pub fn panel() -> Color { Color::Rgb(18, 22, 30) }
pub fn panel_alt() -> Color { Color::Rgb(28, 34, 46) }
pub fn border() -> Color { Color::Rgb(55, 70, 95) }
pub fn border_soft() -> Color { Color::Rgb(40, 52, 72) }
pub fn track() -> Color { Color::Rgb(76, 86, 104) }
pub fn text() -> Color { Color::Rgb(230, 235, 245) }
pub fn muted() -> Color { Color::Rgb(145, 156, 178) }
pub fn accent() -> Color { Color::Rgb(110, 170, 255) }
pub fn naviblue() -> Color { Color::Rgb(0, 0, 128) }
pub fn good() -> Color { Color::Rgb(90, 210, 140) }
pub fn bad() -> Color { Color::Rgb(255, 110, 130) }
pub fn warn() -> Color { Color::Rgb(255, 190, 90) }

pub fn cat_color(cat: &str) -> Color {
    match cat {
        "theoretical" => Color::Rgb(140, 132, 255),
        "technical" => Color::Rgb(80, 220, 200),
        "soft_skills" => Color::Rgb(255, 190, 90),
        _ => muted(),
    }
}

pub fn base() -> Style { Style::default().bg(bg()).fg(text()) }
pub fn surface() -> Style { Style::default().bg(panel()).fg(text()) }
pub fn surface_alt() -> Style { Style::default().bg(panel_alt()).fg(text()) }
pub fn active_pill() -> Style { Style::default().bg(naviblue()).fg(Color::White).add_modifier(Modifier::BOLD) }
pub fn range_active_pill() -> Style { Style::default().bg(Color::Rgb(139, 0, 139)).fg(Color::White).add_modifier(Modifier::BOLD) }
pub fn inactive_pill() -> Style { Style::default().bg(panel_alt()).fg(muted()) }
