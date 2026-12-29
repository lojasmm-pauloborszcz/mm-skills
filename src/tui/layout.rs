//! Monta o que aparece acima da pergunta, de acordo com o espaço.

use ratatui::text::{Line, Span};

use super::Mark;
use super::logo::Logo;
use super::style::{BADGE, CYAN, DIM, GREEN, RED, YELLOW};

/// Espaço reservado à pergunta antes de reduzir o cabeçalho.
const COMFORTABLE: usize = 14;

#[derive(Debug, Clone)]
struct Message {
    mark: Mark,
    title: String,
    details: Vec<String>,
}

#[derive(Default)]
pub(super) struct Layout {
    pub(super) logo: Logo,
    /// Avisos e resumos ligados à próxima pergunta.
    notes: Vec<Message>,
}

impl Layout {
    pub(super) fn say(&mut self, mark: Mark, title: &str, details: &[String]) {
        self.notes.push(Message {
            mark,
            title: title.into(),
            details: details.into(),
        });
    }

    /// Limpa a tela para o próximo passo. Só o logotipo e o nome do app permanecem.
    pub(super) fn answered(&mut self) {
        self.notes.clear();
    }

    /// Nome do app e mensagens, sem limite de altura.
    pub(super) fn summary(&self, width: u16) -> Vec<Line<'static>> {
        let mut lines = badge();
        lines.extend(message_lines(&self.notes, width));
        lines
    }

    /// Linhas acima de um conteúdo que ocupa `needed` linhas. Se faltar espaço, sai
    /// primeiro o logotipo e depois o excesso dos avisos.
    pub(super) fn above(&self, width: u16, height: u16, needed: usize) -> Above {
        let room = usize::from(height).saturating_sub(needed.min(COMFORTABLE));
        let summary = self.summary(width);
        let mut lines = self.logo.lines(width);
        if !lines.is_empty() && lines.len() + 1 + summary.len() <= room {
            lines.push(Line::default());
            lines.extend(summary);
            return Above { lines, logo: true };
        }
        if summary.len() <= room {
            return Above {
                lines: summary,
                logo: false,
            };
        }
        let notes = message_lines(&self.notes, width);
        let mut top = badge();
        let left = room.saturating_sub(top.len());
        let kept = left.saturating_sub(2);
        let hidden = notes.len() - kept;
        top.extend(notes.into_iter().take(kept));
        let more = format!("… mais {hidden} linhas. Aumente a janela para ver tudo");
        top.push(Line::from(vec![
            Span::styled("│  ", DIM),
            Span::styled(more, YELLOW),
        ]));
        top.push(Line::styled("│", DIM));
        Above {
            lines: top,
            logo: false,
        }
    }
}

pub(super) struct Above {
    pub(super) lines: Vec<Line<'static>>,
    /// O logotipo coube e ocupa as primeiras linhas.
    pub(super) logo: bool,
}

fn badge() -> Vec<Line<'static>> {
    vec![
        Line::from(vec![
            Span::styled("┌  ", DIM),
            Span::styled(" mm-skills ", BADGE),
            Span::styled(concat!(" ", env!("CARGO_PKG_VERSION")), DIM),
        ]),
        Line::styled("│", DIM),
    ]
}

fn message_lines(messages: &[Message], width: u16) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for message in messages {
        let mut start = match message.mark {
            Mark::Done => Span::styled("◇  ", GREEN),
            Mark::Info => Span::styled("●  ", CYAN),
            Mark::Warning => Span::styled("▲  ", YELLOW),
            Mark::Error => Span::styled("■  ", RED),
        };
        for row in wrap(&message.title, width) {
            lines.push(Line::from(vec![start, Span::raw(row)]));
            start = Span::styled("│  ", DIM);
        }
        for row in message.details.iter().flat_map(|text| wrap(text, width)) {
            lines.push(Line::from(vec![
                Span::styled("│  ", DIM),
                Span::styled(row, DIM),
            ]));
        }
        lines.push(Line::styled("│", DIM));
    }
    lines
}

fn wrap(text: &str, width: u16) -> Vec<String> {
    let width = usize::from(width.saturating_sub(4)).max(20);
    textwrap::wrap(text, width)
        .into_iter()
        .map(|row| row.into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[Line]) -> String {
        lines.iter().map(|l| format!("{l}\n")).collect()
    }

    fn layout(notes: usize) -> Layout {
        let mut layout = Layout::default();
        let details: Vec<_> = (0..notes).map(|i| format!("linha {i}")).collect();
        layout.say(Mark::Info, "Resumo", &details);
        layout
    }

    #[test]
    fn answering_leaves_only_the_logo_and_the_name() {
        let mut layout = Layout::default();
        layout.answered();
        let clean = text(&layout.above(80, 60, 6).lines);
        assert!(clean.contains("██") && clean.contains("mm-skills"));
        layout.say(Mark::Info, "Resumo", &[]);
        assert!(text(&layout.above(80, 60, 6).lines).contains("Resumo"));
        layout.answered();
        assert_eq!(text(&layout.above(80, 60, 6).lines), clean);
    }

    #[test]
    fn drops_the_logo_before_the_notes() {
        let shown = text(&layout(2).above(80, 14, 6).lines);
        assert!(!shown.contains("██") && shown.contains("mm-skills"));
        assert!(shown.contains("linha 1"));
    }

    #[test]
    fn says_when_notes_were_cut() {
        let lines = layout(40).above(80, 24, 6).lines;
        assert_eq!(lines.len(), 18);
        // Título, 40 linhas e separador, menos as 14 visíveis.
        assert!(text(&lines).contains("mais 28 linhas"), "{}", text(&lines));
    }
}
