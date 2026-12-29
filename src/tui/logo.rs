//! Logotipo da mm.tech seguido de "CLI". Usa a imagem original nos terminais que
//! mostram imagens e um desenho com blocos nos demais.

use std::env;

use image::{DynamicImage, ImageFormat, Rgba, imageops::FilterType};
use ratatui::Frame;
use ratatui::layout::{Rect, Size};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui_image::picker::cap_parser::QueryStdioOptions;
use ratatui_image::picker::{Capability, Picker, ProtocolType};
use ratatui_image::protocol::Protocol;
use ratatui_image::{Image, Resize};

const PNG: &[u8] = include_bytes!("../../assets/logo.png");
/// Espaço da imagem.
const SIZE: Size = Size::new(57, 6);
const QUERY_TIMEOUT_MS: i32 = 1000;

/// Desenho para terminais sem imagens, com dois pontos por coluna e dois por linha. Foi
/// ajustado à mão a essa grade, porque reduzir a imagem deixa o contorno borrado ou
/// serrilhado. `#` é letra e `o` é o ponto vermelho.
const PIXELS: [&str; 12] = [
    "                                                                                                                       ###              ",
    "                                                                                                                       ###              ",
    "                                                                         ###                                           ###              ",
    "                                                                         ###                                           ###              ",
    "   #####  ########    ########      #####  ########    ########      #############     ########          ########      ###   #######    ",
    "   #############################    #############################        ###         ###      ###      ###      ###    ######     ####  ",
    "  #######    #######     ######    #######    #######     ######         ###       ###          ###  ###          ###  ###           ###",
    "  #####       #####       #####    #####       #####       #####         ###       ################  ###               ###           ###",
    " #####       #####       #####    #####       #####       #####          ###       ###               ###               ###           ###",
    " #####       #####       #####    #####       #####       #####  oooo    ###       ###               ###          ###  ###           ###",
    "#####       #####       #####    #####       #####       #####  oooooo   ####        ###       ###     ###      ###    ###           ###",
    "#####       #####       #####    #####       #####       #####   oooo     ########     #########         ########      ###           ###",
];

/// Cada bit do índice é um quarto da célula: em cima à esquerda, em cima à direita, embaixo
/// à esquerda e embaixo à direita.
const QUADRANTS: [char; 16] = [
    ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
];

const DOT: Color = Color::Rgb(242, 44, 54);
const GAP: &str = "  ";

/// Fica centralizado na altura das letras do logotipo, com tom e linha.
const SUFFIX: [(usize, u8, &str); 2] = [(3, 248, "█▀▀ █   █"), (4, 243, "█▄▄ █▄▄ █")];

#[derive(Default)]
pub(super) struct Logo {
    /// Sem imagem, desenha com blocos.
    picture: Option<Protocol>,
}

impl Logo {
    /// Pergunta ao terminal se ele mostra imagens. Chamar antes de ler o teclado.
    pub(super) fn detect() -> Self {
        // O tmux só repassa imagens se a configuração da pessoa for alterada.
        if env::var_os("TMUX").is_some() {
            return Self::default();
        }
        let options = QueryStdioOptions {
            timeout_ms: QUERY_TIMEOUT_MS,
            terminal_background_color_osc: true,
            ..QueryStdioOptions::default()
        };
        let picture = Picker::from_query_stdio_with_options(options)
            .ok()
            .and_then(picture);
        Self { picture }
    }

    /// Linhas do logotipo, ou nada se não couber na largura. Com imagem, o espaço dela
    /// fica vazio até `render_picture`.
    pub(super) fn lines(&self, width: u16) -> Vec<Line<'static>> {
        let mut lines: Vec<Line> = if self.picture.is_some() {
            vec![Line::raw(" ".repeat(SIZE.width.into())); SIZE.height.into()]
        } else {
            PIXELS.chunks(2).map(blocks).collect()
        };
        for (row, shade, text) in SUFFIX {
            lines[row].push_span(GAP);
            lines[row].push_span(Span::styled(text, Color::Indexed(shade)));
        }
        if lines.iter().any(|line| line.width() > width.into()) {
            return Vec::new();
        }
        lines
    }

    pub(super) fn has_picture(&self) -> bool {
        self.picture.is_some()
    }

    pub(super) fn render_picture(&self, frame: &mut Frame) {
        if let Some(picture) = &self.picture {
            let area = Rect::from(SIZE).intersection(frame.area());
            frame.render_widget(Image::new(picture), area);
        }
    }
}

/// Só usa formatos que o próprio terminal confirmou, e não os deduzidos do ambiente.
fn picture(picker: Picker) -> Option<Protocol> {
    if !matches!(
        picker.protocol_type(),
        ProtocolType::Sixel | ProtocolType::Kitty
    ) {
        return None;
    }
    // Sem a cor de fundo, o contorno suavizado ficaria com uma borda visível.
    let background = picker.capabilities().iter().find_map(|found| match found {
        Capability::Background(r, g, b) => Some([*r, *g, *b]),
        _ => None,
    })?;
    let font = picker.font_size();
    let width = u32::from(SIZE.width) * u32::from(font.width);
    let height = u32::from(SIZE.height) * u32::from(font.height);
    let mut image = artwork(background)?
        .resize(width, height, FilterType::Lanczos3)
        .into_rgba8();
    for pixel in image.pixels_mut() {
        *pixel = flatten(*pixel, background);
    }
    // A imagem já está no tamanho certo, então não é redimensionada de novo.
    picker
        .new_protocol(image.into(), SIZE, Resize::Fit(None))
        .ok()
}

/// O sixel não tem meia transparência: mistura o contorno com o fundo. O que é só fundo
/// continua transparente, porque o sixel arredonda as cores e deixaria um retângulo.
fn flatten(pixel: Rgba<u8>, background: [u8; 3]) -> Rgba<u8> {
    let Rgba([r, g, b, alpha]) = pixel;
    if alpha < 8 {
        return Rgba([0; 4]);
    }
    let mix = |ink: u8, paper: u8| {
        let alpha = u32::from(alpha);
        let sum = u32::from(ink) * alpha + u32::from(paper) * (255 - alpha);
        u8::try_from(sum / 255).unwrap_or(u8::MAX)
    };
    let [paper_r, paper_g, paper_b] = background;
    Rgba([mix(r, paper_r), mix(g, paper_g), mix(b, paper_b), u8::MAX])
}

/// O original tem letras brancas. Em fundo claro, elas ficam pretas.
fn artwork(background: [u8; 3]) -> Option<DynamicImage> {
    let mut image = image::load_from_memory_with_format(PNG, ImageFormat::Png)
        .ok()?
        .into_rgba8();
    let brightness: u32 = background.into_iter().map(u32::from).sum();
    if brightness > 3 * 128 {
        for pixel in image.pixels_mut() {
            if let Rgba([255, 255, 255, alpha]) = *pixel {
                *pixel = Rgba([0, 0, 0, alpha]);
            }
        }
    }
    Some(image.into())
}

/// Junta duas linhas de pontos em uma de texto. As letras usam a cor de texto do terminal,
/// para aparecer em tema claro e escuro.
fn blocks(rows: &[&str]) -> Line<'static> {
    let columns = rows.first().map_or(0, |row| row.len() / 2);
    (0..columns)
        .map(|column| {
            let points = rows
                .iter()
                .flat_map(|row| row.bytes().skip(column * 2).take(2));
            let (mut index, mut style) = (0, Style::new());
            for (bit, point) in points.enumerate() {
                if point != b' ' {
                    index |= 1 << bit;
                }
                if point == b'o' {
                    style = style.fg(DOT);
                }
            }
            Span::styled(QUADRANTS[index].to_string(), style)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_in_80_columns() {
        let logo = Logo::default();
        assert_eq!(logo.lines(80).len(), usize::from(SIZE.height));
        assert!(logo.lines(60).is_empty());
    }

    #[test]
    fn turns_points_into_blocks() {
        let line = blocks(&["## #o ", "#   oo"]);
        assert_eq!(line.to_string(), "▛▝▙");
        assert_eq!(line.spans[0].style, Style::new());
        assert_eq!(line.spans[2].style, Style::new().fg(DOT));
    }

    #[test]
    fn drawing_is_even_and_never_mixes_colors_in_a_cell() {
        for rows in PIXELS.chunks(2) {
            assert!(rows.iter().all(|row| row.len() == PIXELS[0].len()));
            for column in (0..rows[0].len()).step_by(2) {
                let cell: String = rows.iter().map(|row| &row[column..column + 2]).collect();
                assert!(!(cell.contains('#') && cell.contains('o')), "{cell}");
            }
        }
    }

    #[test]
    fn blends_only_the_outline() {
        let flat = |pixel| flatten(Rgba(pixel), [12, 12, 12]).0;
        assert_eq!(flat([255, 255, 255, 0]), [0; 4]);
        assert_eq!(flat([242, 44, 54, 255]), [242, 44, 54, 255]);
        assert_eq!(flat([255, 255, 255, 128]), [133, 133, 133, 255]);
    }

    #[test]
    fn letters_contrast_with_the_background() {
        let has = |background, color: [u8; 3]| {
            let image = artwork(background).unwrap().into_rgba8();
            image.pixels().any(|p| p.0[..3] == color && p.0[3] == 255)
        };
        assert!(has([12, 12, 12], [255; 3]) && !has([12, 12, 12], [0; 3]));
        assert!(has([250, 250, 250], [0; 3]) && !has([250, 250, 250], [255; 3]));
        assert!(has([250, 250, 250], [242, 44, 54]));
    }
}
