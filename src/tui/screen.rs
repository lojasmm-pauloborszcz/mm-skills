//! Ligação com o terminal real.

use std::io::{self, Write, stdout};
use std::thread;
use std::time::Duration;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyEvent, KeyEventKind};
use ratatui::crossterm::queue;
use ratatui::crossterm::style::{
    Attribute, Color as TermColor, Print, ResetColor, SetAttribute, SetBackgroundColor,
    SetForegroundColor,
};
use ratatui::crossterm::terminal;
use ratatui::style::{Color, Modifier};
use ratatui::text::{Line, Span, Text};

use super::layout::Layout;
use super::logo::Logo;
use super::prompt::{MultiSelectState, Prompt, Reply, is_cancel};
use super::style::{BOLD, DIM, MAGENTA};
use super::{Mark, MultiSelect, Select, Ui, UiError};

const FRAMES: [&str; 4] = ["◒", "◐", "◓", "◑"];
const TICK: Duration = Duration::from_millis(80);
/// Código usual de um programa encerrado com Ctrl+C.
const INTERRUPTED: i32 = 130;

/// Usa a tela alternativa do terminal, para não apagar o histórico da pessoa.
#[derive(Default)]
pub struct Screen {
    terminal: Option<DefaultTerminal>,
    layout: Layout,
    /// A imagem do logotipo está na tela.
    picture: bool,
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.close();
    }
}

impl Screen {
    pub fn new() -> Self {
        Self::default()
    }

    /// Volta ao terminal normal. Em caso de pânico, o próprio Ratatui faz isso.
    fn close(&mut self) {
        if self.terminal.take().is_some() {
            ratatui::restore();
        }
    }

    /// Desenha o cabeçalho e, abaixo, as linhas geradas para o espaço que sobrar.
    fn draw(&mut self, content: impl Fn(u16, u16) -> Vec<Line<'static>>) -> io::Result<()> {
        let Some(terminal) = &mut self.terminal else {
            return Ok(());
        };
        let layout = &self.layout;
        let size = terminal.size()?;
        let needed = content(size.width, u16::MAX).len();
        let above = layout.above(size.width, size.height, needed);
        let picture = above.logo && layout.logo.has_picture();
        // O Ratatui não apaga imagens ao trocar o texto que as cobria.
        if self.picture && !picture {
            terminal.clear()?;
        }
        self.picture = picture;
        let mut lines = above.lines;
        let used = u16::try_from(lines.len()).unwrap_or(size.height);
        lines.extend(content(size.width, size.height.saturating_sub(used)));
        terminal.draw(|frame| {
            frame.render_widget(Text::from(lines), frame.area());
            if picture {
                layout.logo.render_picture(frame);
            }
        })?;
        Ok(())
    }

    fn ask<P: Prompt>(&mut self, mut prompt: P) -> Result<P::Answer, UiError> {
        let answer = loop {
            self.draw(|width, height| prompt.lines(width, height))?;
            // Qualquer outro evento, como o redimensionamento, só redesenha.
            let Some(key) = pressed(&event::read()?) else {
                continue;
            };
            match prompt.handle(key) {
                Reply::Pending => {}
                Reply::Cancelled => break Err(UiError::Cancelled),
                Reply::Answer(answer) => break Ok(answer),
            }
        };
        self.layout.answered();
        answer
    }

    fn finish(&mut self, text: &str) -> io::Result<()> {
        self.close();
        let width = terminal::size().map_or(80, |(width, _)| width);
        let mut lines = vec![Line::default()];
        lines.extend(self.layout.summary(width));
        lines.push(Line::from(vec![
            Span::styled("└  ", DIM),
            Span::styled(text.to_owned(), BOLD),
        ]));
        lines.push(Line::default());
        print(&lines)
    }
}

/// O Windows também informa quando a tecla é solta.
fn pressed(event: &Event) -> Option<KeyEvent> {
    match event {
        Event::Key(key) if key.kind != KeyEventKind::Release => Some(*key),
        _ => None,
    }
}

impl Ui for Screen {
    fn intro(&mut self) -> Result<(), UiError> {
        self.terminal = Some(ratatui::try_init()?);
        self.layout.logo = Logo::detect();
        Ok(self.draw(|_, _| Vec::new())?)
    }

    fn say(&mut self, mark: Mark, title: &str, details: &[String]) -> Result<(), UiError> {
        self.layout.say(mark, title, details);
        Ok(())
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
        thread::scope(|scope| {
            let worker = scope.spawn(work);
            for frame in FRAMES.iter().cycle() {
                if worker.is_finished() {
                    break;
                }
                // Uma falha no desenho não pode impedir a espera pelo trabalho.
                let _ = self.draw(|_, _| {
                    vec![Line::from(vec![
                        Span::styled(format!("{frame}  "), MAGENTA),
                        Span::raw(format!("{label}…")),
                    ])]
                });
                match event::poll(TICK) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(_) => {
                        thread::sleep(TICK);
                        continue;
                    }
                }
                let key = event::read().ok().as_ref().and_then(pressed);
                if !protect && key.is_some_and(is_cancel) {
                    // A thread não pode ser interrompida, mas ainda não gravou nada.
                    let _ = self.finish("Cancelado. Nada foi alterado");
                    std::process::exit(INTERRUPTED);
                }
            }
        });
        Ok(())
    }

    fn outro(&mut self, text: &str) -> Result<(), UiError> {
        Ok(self.finish(text)?)
    }
}

/// Escreve no terminal normal, onde o texto permanece depois da saída.
fn print(lines: &[Line]) -> io::Result<()> {
    let mut out = stdout();
    for line in lines {
        for span in &line.spans {
            let style = line.style.patch(span.style);
            if let Some(color) = style.fg {
                queue!(out, SetForegroundColor(to_term(color)))?;
            }
            if let Some(color) = style.bg {
                queue!(out, SetBackgroundColor(to_term(color)))?;
            }
            if style.add_modifier.contains(Modifier::BOLD) {
                queue!(out, SetAttribute(Attribute::Bold))?;
            }
            queue!(
                out,
                Print(&span.content),
                SetAttribute(Attribute::Reset),
                ResetColor
            )?;
        }
        queue!(out, Print("\n"))?;
    }
    out.flush()
}

fn to_term(color: Color) -> TermColor {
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
