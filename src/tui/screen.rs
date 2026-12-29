//! Ligação com o terminal real.

use std::io::{self, Stdout, Write, stdout};
use std::thread;
use std::time::Duration;

use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use ratatui::crossterm::style::{
    Attribute, Color as TermColor, Print, ResetColor, SetAttribute, SetBackgroundColor,
    SetForegroundColor,
};
use ratatui::crossterm::terminal::{self, Clear, ClearType, disable_raw_mode, enable_raw_mode};
use ratatui::crossterm::{cursor, execute, queue};
use ratatui::layout::Position;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span, Text};
use ratatui::{Terminal, TerminalOptions, Viewport};

use super::prompt::{MultiSelectState, Prompt, Reply};
use super::style::{BADGE, BOLD, CYAN, DIM, GREEN, RED, YELLOW};
use super::{Mark, MultiSelect, Select, Ui, UiError, logo};

const FRAMES: [&str; 4] = ["◒", "◐", "◓", "◑"];

pub struct Screen {
    out: Stdout,
}

/// Desfaz o modo bruto ao sair do escopo, inclusive em erros e pânicos.
struct RawMode;

impl RawMode {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        Ok(Self)
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        // Não há a quem informar uma falha aqui.
        let _ = disable_raw_mode();
        let _ = execute!(stdout(), cursor::Show);
    }
}

impl Default for Screen {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen {
    pub fn new() -> Self {
        Self { out: stdout() }
    }

    fn width() -> u16 {
        terminal::size().map_or(80, |(width, _)| width)
    }

    /// Escreve no histórico do terminal.
    fn print(&mut self, lines: &[Line]) -> io::Result<()> {
        for line in lines {
            for span in &line.spans {
                let style = line.style.patch(span.style);
                if let Some(color) = style.fg {
                    queue!(self.out, SetForegroundColor(to_term(color)))?;
                }
                if let Some(color) = style.bg {
                    queue!(self.out, SetBackgroundColor(to_term(color)))?;
                }
                if style.add_modifier.contains(Modifier::BOLD) {
                    queue!(self.out, SetAttribute(Attribute::Bold))?;
                }
                queue!(
                    self.out,
                    Print(&span.content),
                    SetAttribute(Attribute::Reset),
                    ResetColor
                )?;
            }
            queue!(self.out, Print("\n"))?;
        }
        self.out.flush()
    }

    fn ask<P: Prompt>(&mut self, mut prompt: P) -> Result<P::Answer, UiError> {
        let answer = self.run_prompt(&mut prompt)?;
        let details = answer.as_ref().map(|a| prompt.summary(a));
        let (mark, detail) = match &details {
            Some(text) => (Span::styled("◇  ", GREEN), text.as_str()),
            None => (Span::styled("■  ", RED), "cancelado"),
        };
        let mut lines = vec![Line::from(vec![
            mark,
            Span::raw(prompt.question().to_owned()),
        ])];
        lines.extend(details_lines(&[detail.to_owned()], Self::width()));
        lines.push(Line::styled("│", DIM));
        self.print(&lines)?;
        answer.ok_or(UiError::Cancelled)
    }

    /// `None` se a pessoa cancelar. Ao terminar, a pergunta é apagada do terminal.
    fn run_prompt<P: Prompt>(&mut self, prompt: &mut P) -> io::Result<Option<P::Answer>> {
        let _raw = RawMode::enter()?;
        let (width, rows) = terminal::size()?;
        // A altura fica fixa durante a pergunta. A última linha sobra para o cursor.
        let limit = rows.saturating_sub(1).max(1);
        let needed = prompt.lines(width, limit).len();
        let height = u16::try_from(needed).unwrap_or(limit).min(limit);
        let mut terminal = Terminal::with_options(
            CrosstermBackend::new(stdout()),
            TerminalOptions {
                viewport: Viewport::Inline(height),
            },
        )?;
        let mut start = Position::ORIGIN;
        let answer = loop {
            terminal.draw(|frame| {
                let area = frame.area();
                start = area.as_position();
                let lines = prompt.lines(area.width, area.height);
                frame.render_widget(Text::from(lines), area);
            })?;
            let Event::Key(key) = event::read()? else {
                continue;
            };
            // O Windows também informa quando a tecla é solta.
            if key.kind == KeyEventKind::Release {
                continue;
            }
            match prompt.handle(key) {
                Reply::Pending => {}
                Reply::Cancelled => break None,
                Reply::Answer(answer) => break Some(answer),
            }
        };
        terminal.clear()?;
        // O histórico continua de onde a pergunta começava.
        terminal.set_cursor_position(start)?;
        Ok(answer)
    }
}

impl Ui for Screen {
    fn intro(&mut self) -> Result<(), UiError> {
        let mut lines = vec![Line::default()];
        lines.extend(logo::lines(Self::width()));
        lines.push(Line::default());
        lines.push(Line::from(vec![
            Span::styled("┌  ", DIM),
            Span::styled(" mm-skills ", BADGE),
            Span::styled(concat!(" ", env!("CARGO_PKG_VERSION")), DIM),
        ]));
        lines.push(Line::styled("│", DIM));
        Ok(self.print(&lines)?)
    }

    fn say(&mut self, mark: Mark, title: &str, details: &[String]) -> Result<(), UiError> {
        let mark = match mark {
            Mark::Done => Span::styled("◇  ", GREEN),
            Mark::Info => Span::styled("●  ", CYAN),
            Mark::Warning => Span::styled("▲  ", YELLOW),
            Mark::Error => Span::styled("■  ", RED),
        };
        let width = Self::width();
        let mut lines = Vec::new();
        for (i, row) in wrap(title, width).into_iter().enumerate() {
            let start = if i == 0 {
                mark.clone()
            } else {
                Span::styled("│  ", DIM)
            };
            lines.push(Line::from(vec![start, Span::raw(row)]));
        }
        lines.extend(details_lines(details, width));
        lines.push(Line::styled("│", DIM));
        Ok(self.print(&lines)?)
    }

    fn select(&mut self, prompt: Select) -> Result<usize, UiError> {
        self.ask(prompt)
    }

    fn multi_select(&mut self, prompt: MultiSelect) -> Result<Vec<usize>, UiError> {
        self.ask(MultiSelectState::new(prompt))
    }

    fn busy(
        &mut self,
        label: &str,
        protect: bool,
        work: &mut (dyn FnMut() + Send),
    ) -> Result<(), UiError> {
        // No modo bruto, Ctrl+C é só uma tecla e não encerra o processo.
        let raw = protect.then(RawMode::enter).transpose()?;
        thread::scope(|scope| {
            let worker = scope.spawn(work);
            let mut frames = FRAMES.iter().cycle();
            while !worker.is_finished() {
                // Uma falha no desenho não pode impedir a espera pelo trabalho.
                let _ = queue!(
                    self.out,
                    Print("\r"),
                    SetForegroundColor(TermColor::Magenta),
                    Print(frames.next().unwrap_or(&FRAMES[0])),
                    ResetColor,
                    Print(format!("  {label}…"))
                );
                let _ = self.out.flush();
                thread::sleep(Duration::from_millis(80));
            }
        });
        execute!(self.out, Print("\r"), Clear(ClearType::CurrentLine))?;
        if raw.is_some() {
            // Descarta o que foi digitado durante a espera.
            while event::poll(Duration::ZERO)? {
                event::read()?;
            }
        }
        Ok(())
    }

    fn outro(&mut self, text: &str) -> Result<(), UiError> {
        let line = Line::from(vec![
            Span::styled("└  ", DIM),
            Span::styled(text.to_owned(), BOLD),
        ]);
        Ok(self.print(&[line, Line::default()])?)
    }
}

fn wrap(text: &str, width: u16) -> Vec<String> {
    let width = usize::from(width.saturating_sub(4)).max(20);
    textwrap::wrap(text, width)
        .into_iter()
        .map(|row| row.into_owned())
        .collect()
}

fn details_lines(details: &[String], width: u16) -> Vec<Line<'static>> {
    details
        .iter()
        .flat_map(|text| wrap(text, width))
        .map(|row| Line::from(vec![Span::styled("│  ", DIM), Span::styled(row, DIM)]))
        .collect()
}

fn to_term(color: ratatui::style::Color) -> TermColor {
    use ratatui::style::Color;
    match color {
        Color::Black => TermColor::Black,
        Color::DarkGray => TermColor::DarkGrey,
        Color::Green => TermColor::DarkGreen,
        Color::Cyan => TermColor::DarkCyan,
        Color::Yellow => TermColor::DarkYellow,
        Color::Red => TermColor::DarkRed,
        Color::Indexed(i) => TermColor::AnsiValue(i),
        _ => TermColor::Reset,
    }
}
