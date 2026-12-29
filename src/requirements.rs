//! Programas exigidos por uma skill. O app só informa o que falta.

use std::ffi::OsStr;

use crate::agents::has_command;
use crate::catalog::{Manifest, Program, System};

/// Programas ausentes, com a instrução de instalação para o sistema.
pub fn missing<'a>(
    manifest: &'a Manifest,
    system: System,
    path: Option<&OsStr>,
) -> Vec<(&'a Program, &'a str)> {
    manifest
        .programs
        .iter()
        .filter_map(|program| Some((program, program.install.get(&system)?.as_str())))
        .filter(|(program, _)| !program.commands.iter().any(|c| has_command(c, path)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_only_programs_of_the_system() {
        let program = |name: &str, system| Program {
            name: name.into(),
            commands: vec!["comando-que-nao-existe".into()],
            install: [(system, "instale".to_owned())].into(),
        };
        let manifest = Manifest {
            programs: vec![program("a", System::Linux), program("b", System::Windows)],
            ..Manifest::default()
        };
        let found = missing(&manifest, System::Linux, None);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].0.name.as_str(), found[0].1), ("a", "instale"));
    }
}
