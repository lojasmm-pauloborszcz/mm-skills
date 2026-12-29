//! Registro do que o app instalou, usado para distinguir skills atualizadas,
//! editadas e que já existiam.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, mem};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::agents::{Destination, Scope};
use crate::catalog::SkillName;
use crate::hash::ContentHash;

const FILE: &str = "estado.json";
const VERSION: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum StateError {
    #[error("não foi possível acessar {}", path.display())]
    Io { path: PathBuf, source: io::Error },
    #[error("o registro foi criado por uma versão mais nova do mm-skills. Atualize o app")]
    NewerVersion,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installation {
    pub skill: SkillName,
    pub destination: Destination,
    pub scope: Scope,
    /// Commit do catálogo de onde a skill veio.
    pub commit: String,
    pub hash: ContentHash,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    installations: Vec<Installation>,
}

#[derive(Debug)]
pub struct Loaded {
    pub state: State,
    /// Cópia do registro anterior, se ele estava ilegível.
    pub corrupted: Option<PathBuf>,
}

#[derive(Deserialize)]
struct Header {
    version: u32,
}

#[derive(Serialize, Deserialize)]
struct Document {
    version: u32,
    installations: Vec<Installation>,
}

impl State {
    /// Lê o registro da pasta de dados. Um registro ilegível é preservado com outro nome.
    pub fn load(data: &Path) -> Result<Loaded, StateError> {
        let path = data.join(FILE);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Loaded {
                    state: Self::default(),
                    corrupted: None,
                });
            }
            Err(source) => return Err(StateError::Io { path, source }),
        };
        // A versão é lida antes, pois o restante pode ter outro formato.
        if serde_json::from_slice::<Header>(&bytes).is_ok_and(|h| h.version > VERSION) {
            return Err(StateError::NewerVersion);
        }
        if let Ok(document) = serde_json::from_slice::<Document>(&bytes) {
            return Ok(Loaded {
                state: Self {
                    installations: document.installations,
                },
                corrupted: None,
            });
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let backup = data.join(format!("estado.ilegivel-{}.json", now.as_nanos()));
        fs::rename(&path, &backup).map_err(|source| StateError::Io { path, source })?;
        Ok(Loaded {
            state: Self::default(),
            corrupted: Some(backup),
        })
    }

    /// Grava por substituição, para que uma interrupção não deixe o arquivo pela metade.
    pub fn save(&self, data: &Path) -> Result<(), StateError> {
        let path = data.join(FILE);
        let write = || -> io::Result<()> {
            fs::create_dir_all(data)?;
            let mut file = NamedTempFile::new_in(data)?;
            let document = Document {
                version: VERSION,
                installations: self.installations.clone(),
            };
            serde_json::to_writer_pretty(&mut file, &document)?;
            file.flush()?;
            file.as_file().sync_all()?;
            file.persist(&path)?;
            Ok(())
        };
        write().map_err(|source| StateError::Io {
            path: path.clone(),
            source,
        })
    }

    pub fn installations(&self) -> &[Installation] {
        &self.installations
    }

    pub fn get(
        &self,
        skill: &SkillName,
        destination: Destination,
        scope: &Scope,
    ) -> Option<&Installation> {
        self.position(skill, destination, scope)
            .map(|i| &self.installations[i])
    }

    /// Registra uma instalação e devolve a anterior no mesmo lugar, se houver.
    pub fn record(&mut self, new: Installation) -> Option<Installation> {
        match self.position(&new.skill, new.destination, &new.scope) {
            Some(i) => Some(mem::replace(&mut self.installations[i], new)),
            None => {
                self.installations.push(new);
                None
            }
        }
    }

    pub fn forget(
        &mut self,
        skill: &SkillName,
        destination: Destination,
        scope: &Scope,
    ) -> Option<Installation> {
        self.position(skill, destination, scope)
            .map(|i| self.installations.remove(i))
    }

    fn position(
        &self,
        skill: &SkillName,
        destination: Destination,
        scope: &Scope,
    ) -> Option<usize> {
        self.installations
            .iter()
            .position(|i| i.skill == *skill && i.destination == destination && i.scope == *scope)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installation(destination: Destination, scope: Scope, commit: &str) -> Installation {
        Installation {
            skill: "minha-skill".parse().unwrap(),
            destination,
            scope,
            commit: commit.into(),
            hash: ContentHash::of_files([("SKILL.md", b"oi".as_slice())]),
        }
    }

    #[test]
    fn missing_file_is_an_empty_state() {
        let dir = tempfile::tempdir().unwrap();
        let loaded = State::load(&dir.path().join("nada")).unwrap();
        assert!(loaded.state.installations().is_empty());
        assert!(loaded.corrupted.is_none());
    }

    #[test]
    fn saves_and_loads() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("nova/pasta");
        let mut state = State::default();
        state.record(installation(Destination::Shared, Scope::Global, "a"));
        state.record(installation(
            Destination::Shared,
            Scope::Project("proj".into()),
            "a",
        ));
        state.save(&data).unwrap();
        state.save(&data).unwrap();
        assert_eq!(State::load(&data).unwrap().state, state);
        assert_eq!(fs::read_dir(&data).unwrap().count(), 1);
    }

    #[test]
    fn records_one_entry_per_place() {
        let mut state = State::default();
        let skill = "minha-skill".parse().unwrap();
        state.record(installation(Destination::Shared, Scope::Global, "a"));
        state.record(installation(Destination::ClaudeCode, Scope::Global, "a"));
        let old = state.record(installation(Destination::Shared, Scope::Global, "b"));
        assert_eq!(old.unwrap().commit, "a");
        assert_eq!(state.installations().len(), 2);
        let get = |s: &State| {
            s.get(&skill, Destination::Shared, &Scope::Global)
                .map(|i| i.commit.clone())
        };
        assert_eq!(get(&state).as_deref(), Some("b"));
        state.forget(&skill, Destination::Shared, &Scope::Global);
        assert_eq!(get(&state), None);
        assert_eq!(state.installations().len(), 1);
    }

    #[test]
    fn keeps_a_copy_of_an_unreadable_file() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE), "{quebrado").unwrap();
        let loaded = State::load(dir.path()).unwrap();
        assert!(loaded.state.installations().is_empty());
        assert_eq!(
            fs::read_to_string(loaded.corrupted.unwrap()).unwrap(),
            "{quebrado"
        );
        assert!(!dir.path().join(FILE).exists());
    }

    #[test]
    fn refuses_and_preserves_a_newer_format() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE), r#"{"version": 2, "outro": 1}"#).unwrap();
        assert!(matches!(
            State::load(dir.path()),
            Err(StateError::NewerVersion)
        ));
        assert!(dir.path().join(FILE).exists());
    }
}
