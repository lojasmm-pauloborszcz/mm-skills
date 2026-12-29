//! Regras do `mm-skills`: detecta ferramentas de codificação e gerencia as skills
//! instaladas nelas. A interface fica em [`tui`] e o fluxo de uso em [`app`].

pub mod agents;
pub mod app;
pub mod catalog;
pub mod hash;
mod http;
pub mod install;
pub mod paths;
pub mod requirements;
pub mod state;
pub mod status;
pub mod tui;
pub mod update;
