//! Monta o que aparece acima da pergunta, de acordo com o espaço.

use ratatui::text::{Line, Span};

use super::style::{BADGE, CYAN, DIM, GREEN, RED, YELLOW};
use super::{Mark, logo};

/// Espaço reservado à pergunta antes de reduzir o cabeçalho.
const COMFORTABLE: usize = 14;

#[derive(Debug, Clone)]
struct Message {
    mark: Mark,
    title: String,
    details: Vec<String>,
}

#[derive(Debug, Default)]
pub(super) struct Layout {
    /// O que foi apurado antes da primeira pergunta. É omitido se faltar espaço.
    info: Vec<Message>,
    /// Avisos e resumos ligados à próxima pergunta.
    notes: Vec<Message>,
    asked: bool,
}

impl Layout {
    pub(super) fn say(&mut self, mark: Mark, title: &str, details: &[String]) {
        let message = Message {
            mark,
            title: title.into(),
            details: details.into(),
        };
        if self.asked {
            self.notes.push(message);
        } else {
            self.info.push(message);
        }
    }

    /// Limpa a tela para o próximo passo. Só o logotipo e o nome do app permanecem.
    pub(super) fn answered(&mut self) {
        self.asked = true;
        self.info.clear();
        self.notes.clear();
    }

    /// Cabeçalho e mensagens, sem limite de altura.
    pub(super) fn full(&self, width: u16) -> Vec<Line<'static>> {
        let mut lines = logo_lines(width);
        lines.extend(badge());
        lines.extend(message_lines(&self.info, width));
        lines.extend(message_lines(&self.notes, width));
        lines
    }

    /// Linhas acima de um conteúdo que ocupa `needed` linhas. Se faltar espaço, saem
    /// primeiro as informações iniciais, depois o logotipo e, por fim, o excesso dos
    /// avisos.
    pub(super) fn above(&self, width: u16, height: u16, needed: usize) -> Vec<Line<'static>> {
        let room = usize::from(height).saturating_sub(needed.min(COMFORTABLE));
        let full = self.full(width);
        if full.len() <= room {
            return full;
        }
        let notes = message_lines(&self.notes, width);
        let mut top = logo_lines(width);
        top.extend(badge());
        if top.len() + notes.len() > room {
            top = badge();
        }
        let left = room.saturating_sub(top.len());
        if notes.len() <= left {
            top.extend(notes);
        } else {
            let kept = left.saturating_sub(2);
            let hidden = notes.len() - kept;
            top.extend(notes.into_iter().take(kept));
            let more = format!("… mais {hidden} linhas. Aumente a janela para ver tudo");
            top.push(Line::from(vec![
                Span::styled("│  ", DIM),
                Span::styled(more, YELLOW),
            ]));
            top.push(Line::styled("│", DIM));
        }
        top
    }
}

fn logo_lines(width: u16) -> Vec<Line<'static>> {
    let mut lines = logo::lines(width);
    if !lines.is_empty() {
        lines.push(Line::default());
    }
    lines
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
        layout.answered();
        let details: Vec<_> = (0..notes).map(|i| format!("linha {i}")).collect();
        layout.say(Mark::Info, "Resumo", &details);
        layout
    }

    #[test]
    fn answering_leaves_only_the_logo_and_the_name() {
        let mut layout = Layout::default();
        layout.say(Mark::Done, "Catálogo", &[]);
        assert!(text(&layout.above(80, 60, 6)).contains("Catálogo"));
        layout.answered();
        let clean = text(&layout.above(80, 60, 6));
        assert!(clean.contains("██") && clean.contains("mm-skills"));
        assert!(!clean.contains("Catálogo"));
        layout.say(Mark::Info, "Resumo", &[]);
        assert!(text(&layout.above(80, 60, 6)).contains("Resumo"));
        layout.answered();
        assert_eq!(text(&layout.above(80, 60, 6)), clean);
    }

    #[test]
    fn drops_the_first_messages_before_the_logo() {
        let mut layout = Layout::default();
        layout.say(Mark::Done, "Catálogo", &vec!["x".into(); 10]);
        let shown = text(&layout.above(80, 24, 6));
        assert!(shown.contains("██") && !shown.contains("Catálogo"));
    }

    #[test]
    fn drops_the_logo_before_the_notes() {
        let shown = text(&layout(2).above(80, 14, 6));
        assert!(!shown.contains("██") && shown.contains("mm-skills"));
        assert!(shown.contains("linha 1"));
    }

    #[test]
    fn says_when_notes_were_cut() {
        let lines = layout(40).above(80, 24, 6);
        assert_eq!(lines.len(), 18);
        // Título, 40 linhas e separador, menos as 14 visíveis.
        assert!(text(&lines).contains("mais 28 linhas"), "{}", text(&lines));
    }
}
