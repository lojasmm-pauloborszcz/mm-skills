//! `skill.toml`: metadados opcionais de uma skill do catálogo.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::SkillName;

const SCHEMA: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum System {
    Linux,
    Windows,
}

impl System {
    pub const CURRENT: Self = if cfg!(windows) {
        Self::Windows
    } else {
        Self::Linux
    };
}

/// Chaves desconhecidas são aceitas, para que versões antigas do app continuem
/// lendo catálogos com campos novos. O validador do catálogo é quem as recusa.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Manifest {
    /// Sistemas suportados. Vazio significa todos.
    #[serde(rename = "sistemas", default)]
    pub systems: Vec<System>,
    #[serde(rename = "dependencias", default)]
    pub dependencies: Vec<SkillName>,
    #[serde(rename = "programas", default)]
    pub programs: Vec<Program>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Program {
    #[serde(rename = "nome")]
    pub name: String,
    /// Basta um deles existir.
    #[serde(rename = "comandos")]
    pub commands: Vec<String>,
    /// Como instalar em cada sistema. O programa só é exigido nos sistemas presentes.
    #[serde(rename = "instalar")]
    pub install: BTreeMap<System, String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("skill.toml inválido: {0}")]
    Invalid(#[from] toml::de::Error),
    #[error("skill.toml exige uma versão mais nova do mm-skills")]
    NewerSchema,
}

#[derive(Deserialize)]
struct Header {
    schema: u32,
}

impl Manifest {
    pub(super) fn parse(text: &str) -> Result<Self, ManifestError> {
        if toml::from_str::<Header>(text)?.schema > SCHEMA {
            return Err(ManifestError::NewerSchema);
        }
        Ok(toml::from_str(text)?)
    }

    pub fn supports(&self, system: System) -> bool {
        self.systems.is_empty() || self.systems.contains(&system)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_field() {
        let manifest = Manifest::parse(
            r#"
            schema = 1
            sistemas = ["linux"]
            dependencias = ["outra"]
            campo-futuro = true

            [[programas]]
            nome = "Python 3"
            comandos = ["python3", "py"]
            instalar.linux = "sudo apt install python3"
            "#,
        )
        .unwrap();
        assert!(manifest.supports(System::Linux));
        assert!(!manifest.supports(System::Windows));
        assert_eq!(manifest.dependencies[0].as_str(), "outra");
        assert_eq!(manifest.programs[0].commands, ["python3", "py"]);
        assert!(manifest.programs[0].install.contains_key(&System::Linux));
    }

    #[test]
    fn no_systems_means_all() {
        assert!(Manifest::default().supports(System::Windows));
    }

    #[test]
    fn newer_schema_asks_for_an_update() {
        // O restante pode ter mudado de formato.
        let error = Manifest::parse("schema = 2\nsistemas = 3").unwrap_err();
        assert!(matches!(error, ManifestError::NewerSchema));
    }

    #[test]
    fn rejects_missing_schema_and_bad_dependency() {
        assert!(Manifest::parse("sistemas = []").is_err());
        assert!(Manifest::parse("schema = 1\ndependencias = [\"../x\"]").is_err());
    }
}
