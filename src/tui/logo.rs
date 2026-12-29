//! Logotipo da mm.tech desenhado com blocos de 1/8 de célula.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

const WIDTH: u16 = 76;

const ART: [&str; 8] = [
    "                                                                  ▏█        ",
    "                                       ▐█▎                        ▏█        ",
    "  ▅▅▂▃▅▆▆▅▖ ▃▅▆▆▅▃  ▅▅▖▂▅▆▆▅▄ ▂▄▆▆▆▄▁▅▅▟█▅▅▅▖ ▃▆▇▁▁▇▅▁  ▁▄▆▇▇▇▅▃  ▏█ ▄▅▆▆▅▃ ",
    " ▗███▀▅▅▜███▃▅▅▜██▋ ███▃▅▅▜███▁▀▅▀███▏▇▍█▇▇▇ ▟▛▆   ▇▜█▖▗█▛▇   ▆█▙ ▏█▛▅▇ ▇▀█▙",
    " ▎██    ▋██▍    ██▋▋██▘    ██▛    ▍██▏ ▍█▎  ▐█▎▄▄▄▄▄▄█▎█▉         ▏█      ▏█",
    "▉██▌    ▎██    ▊██▍▎█▉    ▊██▍    ▏█▊  ▍█▎  ▐█▍▆▆▆▆▆▆▆▉█▉         ▏█      ▏█",
    "▐██▏    ██▋    ▍██ ██▋    ▍██    ▊▛▗▅▅ ▍█▎   ▜█▂    ▟▇▘▝█▙▁   ▂▇▛ ▏█      ▏█",
    "▎█▉    ▋██▎    ██▋▋██▎    ██▋    ▍▙▜██▘ ▂▁▇▇▇▄▅▂▁▇▇▁▃▘  ▆▃▂▇▇▁▂▀  ▏█      ▏█",
];

/// Estilo de cada célula de `ART`: `i` inverte tinta e fundo, `r` é o ponto vermelho e
/// `R` é o ponto invertido. A inversão completa os blocos que só existem alinhados
/// embaixo ou à esquerda.
const STYLES: [&str; 8] = [
    "                                                                  i         ",
    "                                                                  i         ",
    "                                                 ii               i         ",
    "      ii    iii        iii    i i     ii iii   i   i      i   i   i  ii i   ",
    " i      i          i              i    i                          i       i ",
    "i       i      i   i      i       i    i       iiiiiiii           i       i ",
    "               i          i      i rrr i                          i       i ",
    "i      i          i              i rrrr ii    iii  ii   iii  ii   i       i ",
];

const DOT: Color = Color::Rgb(242, 44, 54);

/// Logotipo, ou nada se não couber na largura. Usa a cor de texto do terminal, para
/// aparecer tanto em tema escuro quanto em claro.
pub(super) fn lines(width: u16) -> Vec<Line<'static>> {
    if width < WIDTH {
        return Vec::new();
    }
    ART.iter()
        .zip(STYLES)
        .map(|(art, styles)| {
            art.chars()
                .zip(styles.chars())
                .map(|(block, key)| Span::styled(block.to_string(), style(key)))
                .collect()
        })
        .collect()
}

fn style(key: char) -> Style {
    match key {
        'i' => Style::new().add_modifier(Modifier::REVERSED),
        'r' => Style::new().fg(DOT),
        'R' => Style::new().fg(DOT).add_modifier(Modifier::REVERSED),
        _ => Style::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_in_80_columns_with_even_rows() {
        let rows = lines(80);
        assert_eq!(rows.len(), ART.len());
        assert!(rows.iter().all(|row| row.width() == usize::from(WIDTH)));
        assert!(lines(WIDTH - 1).is_empty());
    }

    #[test]
    fn every_block_has_a_style() {
        for (art, styles) in ART.iter().zip(STYLES) {
            assert_eq!(art.chars().count(), styles.chars().count());
            assert!(styles.chars().all(|key| " irR".contains(key)));
        }
    }
}
