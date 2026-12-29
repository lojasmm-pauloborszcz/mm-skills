use std::env;
use std::io::{IsTerminal, stdin, stdout};
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, bail};
use mm_skills::app::{self, AppError, Environment};
use mm_skills::catalog::Source;
use mm_skills::paths::Paths;
use mm_skills::tui::{Screen, Ui, UiError};

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("Erro: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<bool> {
    match env::args_os().nth(1) {
        None => {}
        Some(arg) if arg == "--version" || arg == "-V" => {
            println!("mm-skills {}", env!("CARGO_PKG_VERSION"));
            return Ok(true);
        }
        Some(_) => bail!("o mm-skills não recebe comandos. Execute sem argumentos"),
    }
    if !stdin().is_terminal() || !stdout().is_terminal() {
        bail!("o mm-skills precisa ser aberto em um terminal");
    }
    let paths = Paths::from_system().context("a pasta do usuário não foi encontrada")?;
    let source = Source::from_config(&paths.config_file)?;
    let environment = Environment {
        current_dir: env::current_dir().context("a pasta atual não existe mais")?,
        home: paths.home,
        data: paths.data,
        path: env::var_os("PATH"),
        windows_users: env::var_os("WSL_DISTRO_NAME").map(|_| PathBuf::from("/mnt/c/Users")),
    };
    let mut screen = Screen::new();
    let fetch = || source.fetch().map_err(|e| e.to_string());
    match app::run(&mut screen, &environment, &source.to_string(), &fetch) {
        Err(AppError::Ui(UiError::Cancelled)) => {
            screen.outro("Cancelado. Nada foi alterado")?;
            Ok(true)
        }
        result => Ok(result?),
    }
}
