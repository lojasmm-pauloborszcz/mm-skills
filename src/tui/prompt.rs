//! Perguntas. Só guardam estado e geram linhas: não leem nem escrevem no terminal.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::text::{Line, Span};

use super::style::{BOLD, CYAN, DIM, GREEN, UNDERLINED, YELLOW};

/// Menor quantidade de opções visíveis, mesmo em terminais baixos.
const MIN_VISIBLE: usize = 3;
const DESCRIPTION_LINES: usize = 3;
const SEARCH_FROM: usize = 9;

#[derive(Debug, Clone, Default)]
pub struct Choice {
    pub label: String,
    /// Texto curto ao lado do nome.
    pub hint: String,
    /// Texto mostrado abaixo da lista quando a opção está em foco.
    pub description: String,
    pub selected: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Select {
    pub question: String,
    pub choices: Vec<Choice>,
    /// Opção em foco no início.
    pub cursor: usize,
}

/// Grupo mostrado antes das opções, sempre incluído.
#[derive(Debug, Clone)]
pub struct Pinned {
    pub title: String,
    pub note: String,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct MultiSelect {
    pub question: String,
    pub pinned: Option<Pinned>,
    /// Título do grupo de opções, quando há um grupo fixo.
    pub section: String,
    pub choices: Vec<Choice>,
    pub required: bool,
}

pub(super) enum Reply<T> {
    Pending,
    Cancelled,
    Answer(T),
}

/// Parte comum das perguntas, usada pela tela.
pub(super) trait Prompt {
    type Answer;

    fn handle(&mut self, key: KeyEvent) -> Reply<Self::Answer>;

    /// Linhas em até `height`, com o trilho à esquerda.
    fn lines(&self, width: u16, height: u16) -> Vec<Line<'static>>;

    fn question(&self) -> &str;

    /// Resumo da resposta, que fica no histórico do terminal.
    fn summary(&self, answer: &Self::Answer) -> String;
}

fn is_cancel(key: KeyEvent) -> bool {
    key.code == KeyCode::Esc
        || (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL))
}

fn rail(spans: impl IntoIterator<Item = Span<'static>>) -> Line<'static> {
    let mut line = Line::from(Span::styled("│  ", DIM));
    line.extend(spans);
    line
}

fn question_line(question: &str) -> Line<'static> {
    Line::from(vec![
        Span::styled("◆  ", GREEN),
        Span::styled(question.to_owned(), BOLD),
    ])
}

fn section_line(title: &str, note: &str, width: u16) -> Line<'static> {
    let mut spans = vec![
        Span::styled("── ", DIM),
        Span::styled(title.to_owned(), BOLD),
        Span::styled(" ──", DIM),
    ];
    if !note.is_empty() {
        spans.push(Span::styled(format!(" {note} ──"), DIM));
    }
    let used: usize = 3 + spans.iter().map(Span::width).sum::<usize>();
    let rest = usize::from(width).min(64).saturating_sub(used);
    spans.push(Span::styled("─".repeat(rest), DIM));
    rail(spans)
}

fn choice_line(choice: &Choice, bullet: Span<'static>, focused: bool) -> Line<'static> {
    let (pointer, label) = if focused {
        (Span::styled("❯ ", CYAN), UNDERLINED)
    } else {
        (Span::raw("  "), ratatui::style::Style::new())
    };
    let mut line = Line::from(vec![
        Span::styled("│ ", DIM),
        pointer,
        bullet,
        Span::raw(" "),
        Span::styled(choice.label.clone(), label),
    ]);
    if !choice.hint.is_empty() {
        line.push_span(Span::styled(format!(" ({})", choice.hint), DIM));
    }
    line
}

fn description_lines(text: &str, width: u16) -> Vec<Line<'static>> {
    if text.is_empty() {
        return Vec::new();
    }
    let options = textwrap::Options::new(usize::from(width.saturating_sub(4)).max(20));
    let wrapped = textwrap::wrap(text, options);
    let cut = wrapped.len() > DESCRIPTION_LINES;
    let mut lines = vec![rail([])];
    for (i, row) in wrapped.iter().take(DESCRIPTION_LINES).enumerate() {
        let mut row = row.to_string();
        if cut && i + 1 == DESCRIPTION_LINES {
            row.push('…');
        }
        lines.push(rail([Span::styled(row, DIM)]));
    }
    lines
}

/// Trecho da lista que mantém o foco visível.
fn window(cursor: usize, total: usize, visible: usize) -> std::ops::Range<usize> {
    let visible = visible.min(total);
    let start = (cursor + 1).saturating_sub(visible).min(total - visible);
    start..start + visible
}

fn step(cursor: &mut usize, total: usize, code: KeyCode) {
    if total == 0 {
        return;
    }
    match code {
        KeyCode::Up => *cursor = (*cursor + total - 1) % total,
        KeyCode::Down => *cursor = (*cursor + 1) % total,
        KeyCode::Home => *cursor = 0,
        KeyCode::End => *cursor = total - 1,
        _ => {}
    }
}

/// Opções visíveis e avisos de quantas ficaram fora, em `room` linhas.
fn list_lines(
    rows: &[(Line<'static>, Line<'static>)],
    cursor: usize,
    room: usize,
) -> Vec<Line<'static>> {
    let total = rows.len();
    let visible = if total <= room.max(MIN_VISIBLE) {
        total
    } else {
        // Reserva as linhas de "mais" acima e abaixo.
        room.saturating_sub(2).max(MIN_VISIBLE)
    };
    let shown = window(cursor, total, visible);
    let more = |arrow: &str, n: usize| {
        (n > 0).then(|| rail([Span::styled(format!("{arrow} mais {n}"), DIM)]))
    };
    let mut lines = Vec::new();
    lines.extend(more("↑", shown.start));
    for i in shown.clone() {
        let (normal, focused) = &rows[i];
        lines.push(if i == cursor { focused } else { normal }.clone());
    }
    lines.extend(more("↓", total - shown.end));
    lines
}

fn row(choice: &Choice, bullet: Span<'static>) -> (Line<'static>, Line<'static>) {
    (
        choice_line(choice, bullet.clone(), false),
        choice_line(choice, bullet, true),
    )
}

impl Prompt for Select {
    type Answer = usize;

    fn handle(&mut self, key: KeyEvent) -> Reply<usize> {
        if is_cancel(key) {
            return Reply::Cancelled;
        }
        if key.code == KeyCode::Enter {
            return Reply::Answer(self.cursor);
        }
        step(&mut self.cursor, self.choices.len(), key.code);
        Reply::Pending
    }

    fn lines(&self, _: u16, height: u16) -> Vec<Line<'static>> {
        let mut lines = vec![
            question_line(&self.question),
            rail([Span::styled("↑↓ mover, enter confirmar, esc cancelar", DIM)]),
            rail([]),
        ];
        let rows: Vec<_> = self
            .choices
            .iter()
            .enumerate()
            .map(|(i, choice)| {
                let bullet = if i == self.cursor {
                    Span::styled("●", GREEN)
                } else {
                    Span::styled("○", DIM)
                };
                row(choice, bullet)
            })
            .collect();
        let room = usize::from(height).saturating_sub(lines.len() + 1);
        lines.extend(list_lines(&rows, self.cursor, room));
        lines.push(Line::styled("└", DIM));
        lines
    }

    fn question(&self) -> &str {
        &self.question
    }

    fn summary(&self, answer: &usize) -> String {
        self.choices[*answer].label.clone()
    }
}

/// Pergunta de múltipla escolha em andamento.
pub(super) struct MultiSelectState {
    prompt: MultiSelect,
    /// Posição entre as opções que passam na busca.
    cursor: usize,
    search: String,
    warn_empty: bool,
}

impl MultiSelectState {
    pub(super) fn new(prompt: MultiSelect) -> Self {
        Self {
            prompt,
            cursor: 0,
            search: String::new(),
            warn_empty: false,
        }
    }

    fn searchable(&self) -> bool {
        self.prompt.choices.len() >= SEARCH_FROM
    }

    fn matches(&self) -> Vec<usize> {
        let term = self.search.to_lowercase();
        let choices = self.prompt.choices.iter().enumerate();
        choices
            .filter(|(_, c)| {
                c.label.to_lowercase().contains(&term)
                    || c.description.to_lowercase().contains(&term)
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn selected(&self) -> Vec<usize> {
        let choices = self.prompt.choices.iter().enumerate();
        choices
            .filter(|(_, c)| c.selected)
            .map(|(i, _)| i)
            .collect()
    }

    /// Itens fixos e marcados, abreviados.
    fn selected_names(&self, limit: usize) -> String {
        let pinned = self.prompt.pinned.iter().flat_map(|p| p.items.iter());
        let marked = self.prompt.choices.iter().filter(|c| c.selected);
        let names: Vec<&str> = pinned
            .map(String::as_str)
            .chain(marked.map(|c| c.label.as_str()))
            .collect();
        let shown = names[..names.len().min(limit)].join(", ");
        match names.len().saturating_sub(limit) {
            0 if names.is_empty() => "nenhuma".into(),
            0 => shown,
            rest => format!("{shown} +{rest}"),
        }
    }
}

impl MultiSelectState {
    /// Grupo fixo e título das demais opções. Se não couber em `room` linhas,
    /// os itens fixos ocupam uma linha só.
    fn pinned_lines(&self, width: u16, room: usize) -> Vec<Line<'static>> {
        const CHROME: usize = 3;
        let Some(pinned) = &self.prompt.pinned else {
            return Vec::new();
        };
        let mut lines = vec![section_line(&pinned.title, &pinned.note, width)];
        if room >= pinned.items.len() + CHROME {
            lines.extend(pinned.items.iter().map(|item| {
                rail([
                    Span::styled("  ● ", GREEN),
                    Span::styled(item.clone(), BOLD),
                ])
            }));
        } else {
            lines.push(rail([Span::raw(format!("  {}", pinned.items.join(", ")))]));
        }
        lines.push(rail([]));
        lines.push(section_line(&self.prompt.section, "", width));
        lines
    }

    /// Descrição da opção em foco e resumo da seleção.
    fn bottom_lines(&self, matches: &[usize], width: u16) -> Vec<Line<'static>> {
        let describe = |i: usize| description_lines(&self.prompt.choices[i].description, width);
        let mut lines = matches
            .get(self.cursor)
            .map(|&i| describe(i))
            .unwrap_or_default();
        // Altura constante, para a lista não pular quando o foco muda.
        let tallest = (0..self.prompt.choices.len())
            .map(|i| describe(i).len())
            .max();
        lines.resize_with(tallest.unwrap_or_default(), || rail([]));
        lines.push(rail([]));
        lines.push(if self.warn_empty {
            rail([Span::styled("Marque ao menos uma opção com espaço", YELLOW)])
        } else {
            rail([
                Span::styled("Selecionadas: ", GREEN),
                Span::raw(self.selected_names(3)),
            ])
        });
        lines.push(Line::styled("└", DIM));
        lines
    }
}

impl Prompt for MultiSelectState {
    type Answer = Vec<usize>;

    fn handle(&mut self, key: KeyEvent) -> Reply<Vec<usize>> {
        if is_cancel(key) {
            return Reply::Cancelled;
        }
        self.warn_empty = false;
        let matches = self.matches();
        match key.code {
            KeyCode::Enter => {
                let selected = self.selected();
                if selected.is_empty() && self.prompt.required {
                    self.warn_empty = true;
                } else {
                    return Reply::Answer(selected);
                }
            }
            KeyCode::Char(' ') => {
                if let Some(&i) = matches.get(self.cursor) {
                    let choice = &mut self.prompt.choices[i];
                    choice.selected = !choice.selected;
                }
            }
            KeyCode::Char(c)
                if self.searchable() && !key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                self.search.push(c);
                self.cursor = 0;
            }
            KeyCode::Backspace => {
                self.search.pop();
                self.cursor = 0;
            }
            code => step(&mut self.cursor, matches.len(), code),
        }
        Reply::Pending
    }

    fn lines(&self, width: u16, height: u16) -> Vec<Line<'static>> {
        let matches = self.matches();
        let mut help = Vec::new();
        if self.searchable() {
            help.push(rail([
                Span::styled("Buscar: ", DIM),
                Span::raw(self.search.clone()),
                Span::raw("█"),
            ]));
        }
        help.push(rail([Span::styled(
            "↑↓ mover, espaço marcar, enter confirmar, esc cancelar",
            DIM,
        )]));
        help.push(rail([]));

        let bottom = self.bottom_lines(&matches, width);
        let rows: Vec<_> = matches
            .iter()
            .map(|&i| {
                let choice = &self.prompt.choices[i];
                let bullet = if choice.selected {
                    Span::styled("●", GREEN)
                } else {
                    Span::styled("○", DIM)
                };
                row(choice, bullet)
            })
            .collect();

        let mut lines = vec![question_line(&self.prompt.question), rail([])];
        let fixed = lines.len() + help.len() + bottom.len();
        let room = usize::from(height).saturating_sub(fixed);
        lines.extend(self.pinned_lines(width, room.saturating_sub(self.prompt.choices.len())));
        lines.extend(help);
        let room = usize::from(height).saturating_sub(lines.len() + bottom.len());
        if rows.is_empty() {
            lines.push(rail([Span::styled("Nenhum resultado", DIM)]));
        } else {
            lines.extend(list_lines(&rows, self.cursor, room));
        }
        lines.extend(bottom);
        lines
    }

    fn question(&self) -> &str {
        &self.prompt.question
    }

    fn summary(&self, _: &Vec<usize>) -> String {
        self.selected_names(usize::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(prompt: &mut MultiSelectState, code: KeyCode) -> Option<Vec<usize>> {
        match prompt.handle(KeyEvent::from(code)) {
            Reply::Answer(answer) => Some(answer),
            _ => None,
        }
    }

    fn multi(total: usize) -> MultiSelectState {
        MultiSelectState::new(MultiSelect {
            question: "Quais?".into(),
            choices: (0..total)
                .map(|i| Choice {
                    label: format!("skill-{i}"),
                    ..Choice::default()
                })
                .collect(),
            required: true,
            ..MultiSelect::default()
        })
    }

    fn text(lines: &[Line]) -> String {
        lines.iter().map(|l| format!("{l}\n")).collect()
    }

    #[test]
    fn marks_and_confirms() {
        let mut prompt = multi(3);
        assert_eq!(press(&mut prompt, KeyCode::Enter), None);
        assert!(text(&prompt.lines(80, 24)).contains("Marque ao menos uma"));
        press(&mut prompt, KeyCode::Up);
        press(&mut prompt, KeyCode::Char(' '));
        press(&mut prompt, KeyCode::Down);
        press(&mut prompt, KeyCode::Char(' '));
        assert!(text(&prompt.lines(80, 24)).contains("Selecionadas: skill-0, skill-2"));
        assert_eq!(press(&mut prompt, KeyCode::Enter), Some(vec![0, 2]));
    }

    #[test]
    fn searches_and_keeps_what_was_marked() {
        let mut prompt = multi(12);
        press(&mut prompt, KeyCode::Char(' '));
        for c in "-11".chars() {
            press(&mut prompt, KeyCode::Char(c));
        }
        press(&mut prompt, KeyCode::Char(' '));
        let shown = text(&prompt.lines(80, 24));
        assert!(shown.contains("skill-11") && !shown.contains("○ skill-1 "));
        press(&mut prompt, KeyCode::Char('x'));
        press(&mut prompt, KeyCode::Char(' '));
        assert!(text(&prompt.lines(80, 24)).contains("Nenhum resultado"));
        assert_eq!(press(&mut prompt, KeyCode::Enter), Some(vec![0, 11]));
    }

    #[test]
    fn long_lists_scroll_within_the_height() {
        let mut prompt = multi(30);
        press(&mut prompt, KeyCode::End);
        let lines = prompt.lines(80, 16);
        assert!(lines.len() <= 16, "{}", text(&lines));
        let shown = text(&lines);
        assert!(shown.contains("❯ ○ skill-29") && shown.contains("↑ mais"));
    }

    #[test]
    fn draws_the_pinned_group() {
        let mut prompt = multi(1);
        prompt.prompt.pinned = Some(Pinned {
            title: "Compartilhada (.agents/skills)".into(),
            note: "sempre incluída".into(),
            items: vec!["Codex".into(), "Cursor".into()],
        });
        prompt.prompt.section = "Outras".into();
        let lines = prompt.lines(80, 24);
        // A tela reserva só as linhas necessárias, e o desenho não pode mudar com isso.
        let height = u16::try_from(lines.len()).unwrap();
        assert_eq!(prompt.lines(80, height), lines);
        let shown = text(&lines);
        let expected = "\
◆  Quais?
│  
│  ── Compartilhada (.agents/skills) ── sempre incluída ────────
│    ● Codex
│    ● Cursor
│  
│  ── Outras ───────────────────────────────────────────────────
│  ↑↓ mover, espaço marcar, enter confirmar, esc cancelar
│  
│ ❯ ○ skill-0
│  
│  Selecionadas: Codex, Cursor
└
";
        assert_eq!(shown, expected);
        assert!(text(&prompt.lines(80, 12)).contains("Codex, Cursor"));
    }

    #[test]
    fn height_does_not_depend_on_the_focus() {
        let mut prompt = multi(3);
        prompt.prompt.choices[1].description = "palavra ".repeat(60);
        let before = prompt.lines(80, 24).len();
        press(&mut prompt, KeyCode::Down);
        let lines = prompt.lines(80, 24);
        assert_eq!(lines.len(), before);
        assert!(text(&lines).contains('…'));
    }

    #[test]
    fn select_wraps_around_and_cancels() {
        let mut select = Select {
            choices: vec![Choice::default(), Choice::default()],
            ..Select::default()
        };
        select.handle(KeyEvent::from(KeyCode::Up));
        assert!(matches!(
            select.handle(KeyEvent::from(KeyCode::Enter)),
            Reply::Answer(1)
        ));
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert!(matches!(select.handle(ctrl_c), Reply::Cancelled));
    }

    #[test]
    fn window_always_contains_the_cursor() {
        for cursor in 0..10 {
            let range = window(cursor, 10, 4);
            assert!(range.contains(&cursor) && range.len() == 4);
        }
    }
}
