//! Catálogo de skills: origem, download e leitura do arquivo compactado.

mod archive;
mod manifest;
mod source;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

pub use archive::ArchiveError;
pub use manifest::{Manifest, Program, System};
pub use source::{ConfigError, DownloadError, Source};

use crate::hash::ContentHash;

/// Nome de skill válido: minúsculas, números e hífens. Seguro como nome de pasta.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SkillName(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("nome de skill inválido: {0:?}")]
pub struct InvalidName(String);

impl SkillName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SkillName {
    type Error = InvalidName;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        let valid = name.len() <= 64
            && name.split('-').all(|part| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            });
        if valid {
            Ok(Self(name))
        } else {
            Err(InvalidName(name))
        }
    }
}

impl FromStr for SkillName {
    type Err = InvalidName;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        name.to_owned().try_into()
    }
}

impl From<SkillName> for String {
    fn from(name: SkillName) -> Self {
        name.0
    }
}

impl fmt::Display for SkillName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillFile {
    pub bytes: Vec<u8>,
    pub executable: bool,
}

#[derive(Debug, Clone)]
pub struct Skill {
    pub description: String,
    pub manifest: Manifest,
    pub hash: ContentHash,
    /// Arquivos a instalar, por caminho relativo com `/`. Não inclui o `skill.toml`.
    pub files: BTreeMap<String, SkillFile>,
}

#[derive(Debug, Clone)]
pub struct Catalog {
    pub commit: String,
    pub skills: BTreeMap<SkillName, Skill>,
    /// Skills ignoradas por estarem malformadas. Não impedem o uso das demais.
    pub problems: Vec<Problem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Nome da pasta no catálogo.
    pub folder: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a skill {skill} depende de {dependency}, que não está no catálogo")]
pub struct MissingDependency {
    pub skill: SkillName,
    pub dependency: SkillName,
}

impl Catalog {
    /// As skills pedidas e tudo de que dependem, sem repetir, com as dependências antes.
    pub fn with_dependencies<'a>(
        &self,
        skills: impl IntoIterator<Item = &'a SkillName>,
    ) -> Result<Vec<SkillName>, MissingDependency> {
        let mut visited = BTreeSet::new();
        let mut ordered = Vec::new();
        for skill in skills {
            self.visit(skill, &mut visited, &mut ordered)?;
        }
        Ok(ordered)
    }

    fn visit(
        &self,
        name: &SkillName,
        visited: &mut BTreeSet<SkillName>,
        ordered: &mut Vec<SkillName>,
    ) -> Result<(), MissingDependency> {
        // Marcar antes de descer também encerra dependências circulares.
        if !visited.insert(name.clone()) {
            return Ok(());
        }
        if let Some(skill) = self.skills.get(name) {
            for dependency in &skill.manifest.dependencies {
                if !self.skills.contains_key(dependency) {
                    return Err(MissingDependency {
                        skill: name.clone(),
                        dependency: dependency.clone(),
                    });
                }
                self.visit(dependency, visited, ordered)?;
            }
        }
        ordered.push(name.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_safe_names() {
        for name in ["a", "deploy-local-lojasmm", "v2"] {
            assert!(name.parse::<SkillName>().is_ok(), "{name}");
        }
        let long = "a".repeat(65);
        for name in [
            "", "-a", "a-", "a--b", "A", "a/b", "..", "ação", "a.b", &long,
        ] {
            assert!(name.parse::<SkillName>().is_err(), "{name}");
        }
    }

    #[test]
    fn deserialization_validates_names() {
        assert!(serde_json::from_str::<SkillName>(r#""../fora""#).is_err());
    }
}
