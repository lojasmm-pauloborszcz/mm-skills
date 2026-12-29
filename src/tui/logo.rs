use ratatui::style::{Color, Style};
use ratatui::text::Line;

type Glyph = [&'static str; 6];

const M: Glyph = [
    "███╗   ███╗",
    "████╗ ████║",
    "██╔████╔██║",
    "██║╚██╔╝██║",
    "██║ ╚═╝ ██║",
    "╚═╝     ╚═╝",
];
const SPACE: Glyph = ["   "; 6];
const S: Glyph = [
    "███████╗",
    "██╔════╝",
    "███████╗",
    "╚════██║",
    "███████║",
    "╚══════╝",
];
const K: Glyph = [
    "██╗  ██╗",
    "██║ ██╔╝",
    "█████╔╝ ",
    "██╔═██╗ ",
    "██║  ██╗",
    "╚═╝  ╚═╝",
];
const I: Glyph = ["██╗", "██║", "██║", "██║", "██║", "╚═╝"];
const L: Glyph = [
    "██╗     ",
    "██║     ",
    "██║     ",
    "██║     ",
    "███████╗",
    "╚══════╝",
];
const WORD: [Glyph; 9] = [M, M, SPACE, S, K, I, L, L, S];
/// Tons de cinza da paleta de 256 cores, do claro ao escuro.
const SHADES: [u8; 6] = [250, 248, 245, 243, 240, 238];

/// Logotipo, ou nada se não couber na largura.
pub(super) fn lines(width: u16) -> Vec<Line<'static>> {
    let rows: Vec<_> = SHADES
        .iter()
        .enumerate()
        .map(|(row, shade)| {
            let text: String = WORD.iter().map(|glyph| glyph[row]).collect();
            Line::styled(text, Style::new().fg(Color::Indexed(*shade)))
        })
        .collect();
    if rows.iter().any(|row| row.width() > usize::from(width)) {
        return Vec::new();
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_in_80_columns_with_even_rows() {
        let rows = lines(80);
        assert_eq!(rows.len(), 6);
        assert!(rows.iter().all(|row| row.width() == rows[0].width()));
        assert!(lines(40).is_empty());
    }
}
