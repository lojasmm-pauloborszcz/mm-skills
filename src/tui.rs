//! Interface em passos. Cada pergunta ocupa a tela sozinha, abaixo do cabeçalho.

mod layout;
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

    /// Antes da primeira pergunta, o texto entra no cabeçalho e fica visível até o fim.
    /// Depois dela, acompanha só a pergunta seguinte ou o resultado.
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

    /// Encerra a tela e deixa o cabeçalho e o resultado no histórico do terminal.
    fn outro(&mut self, text: &str) -> Result<(), UiError>;
}
