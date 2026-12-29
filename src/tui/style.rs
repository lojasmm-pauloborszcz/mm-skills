use ratatui::style::{Color, Modifier, Style};

pub(super) const DIM: Style = Style::new().fg(Color::DarkGray);
pub(super) const GREEN: Style = Style::new().fg(Color::Green);
pub(super) const CYAN: Style = Style::new().fg(Color::Cyan);
pub(super) const YELLOW: Style = Style::new().fg(Color::Yellow);
pub(super) const RED: Style = Style::new().fg(Color::Red);
pub(super) const BOLD: Style = Style::new().add_modifier(Modifier::BOLD);
pub(super) const UNDERLINED: Style = Style::new().add_modifier(Modifier::UNDERLINED);
pub(super) const BADGE: Style = Style::new().fg(Color::Black).bg(Color::Cyan);
pub(super) const MAGENTA: Style = Style::new().fg(Color::Magenta);
