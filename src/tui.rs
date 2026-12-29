//! Interface em passos, desenhada na sequência do terminal, sem tela cheia.

mod logo;
mod prompt;
mod screen;
mod style;

use std::io;

pub use prompt::{Choice, MultiSelect, Pinned, Select};
pub use screen::Screen;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Done,
    Info,
    Warning,
    Error,
}

#[derive(Debug, thiserror::Error)]
pub enum UiError {
    #[error("cancelado")]
    Cancelled,
    #[error("falha no terminal: {0}")]
    Io(#[from] io::Error),
}

/// O que o fluxo precisa da interface. Os testes usam uma versão com respostas prontas.
pub trait Ui {
    fn intro(&mut self) -> Result<(), UiError>;

    fn say(&mut self, mark: Mark, title: &str, details: &[String]) -> Result<(), UiError>;

    /// Devolve a posição da opção escolhida.
    fn select(&mut self, prompt: Select) -> Result<usize, UiError>;

    /// Devolve as posições marcadas.
    fn multi_select(&mut self, prompt: MultiSelect) -> Result<Vec<usize>, UiError>;

    /// Mostra uma animação durante o trabalho. Com `protect`, Ctrl+C não o interrompe.
    fn busy(
        &mut self,
        label: &str,
        protect: bool,
        work: &mut (dyn FnMut() + Send),
    ) -> Result<(), UiError>;

    fn outro(&mut self, text: &str) -> Result<(), UiError>;
}
