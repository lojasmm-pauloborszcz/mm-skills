//! Situação de cada skill em cada destino: compara disco, registro e catálogo.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::agents::{Destination, LEGACY_DIRS, Scope};
use crate::catalog::{Catalog, SkillName};
use crate::hash::ContentHash;
use crate::state::State;

/// Onde o app trabalha nesta execução.
#[derive(Debug, Clone)]
pub struct Location {
    pub home: PathBuf,
    pub data: PathBuf,
    pub scope: Scope,
}

impl Location {
    pub fn skill_dir(&self, skill: &SkillName, destination: Destination) -> PathBuf {
        destination
            .skills_dir(&self.home, &self.scope)
            .join(skill.as_str())
    }
}

/// O que existe no lugar de uma skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnDisk {
    Nothing,
    Folder(ContentHash),
    /// Link simbólico ou arquivo comum. Nunca é seguido.
    Other,
}

impl OnDisk {
    pub fn read(path: &Path) -> io::Result<Self> {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => ContentHash::of_dir(path).map(Self::Folder),
            Ok(_) => Ok(Self::Other),
            Err(e) if is_absent(&e) => Ok(Self::Nothing),
            Err(e) => Err(e),
        }
    }

    pub fn is(&self, hash: &ContentHash) -> bool {
        matches!(self, Self::Folder(found) if found == hash)
    }
}

/// Um arquivo no lugar de uma das pastas do caminho também significa ausência.
fn is_absent(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    /// Não está no destino.
    New,
    Installed,
    /// Há versão mais recente no catálogo.
    Outdated,
    /// Alterada depois de instalada. Fica congelada até ser restaurada.
    Edited,
    /// Já existia, com o mesmo conteúdo do catálogo.
    Adoptable,
    /// Já existia, com outro conteúdo.
    Conflicting,
    /// Instalada pelo app, mas não existe mais no catálogo.
    Retired,
    /// Instalada pelo app e apagada por fora.
    Deleted,
}

impl Status {
    fn of(
        disk: &OnDisk,
        recorded: Option<&ContentHash>,
        catalog: Option<&ContentHash>,
        has_catalog: bool,
    ) -> Self {
        let matches_catalog = catalog.is_some_and(|hash| disk.is(hash));
        match (disk, recorded) {
            (OnDisk::Nothing, None) => Self::New,
            (OnDisk::Nothing, Some(_)) => Self::Deleted,
            (_, Some(hash)) if disk.is(hash) => {
                if matches_catalog || !has_catalog {
                    Self::Installed
                } else if catalog.is_some() {
                    Self::Outdated
                } else {
                    Self::Retired
                }
            }
            // Inclui a skill atualizada à mão para a versão do catálogo.
            _ if matches_catalog => Self::Adoptable,
            (_, Some(_)) => Self::Edited,
            (_, None) => Self::Conflicting,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub status: Status,
    pub disk: OnDisk,
}

#[derive(Debug, thiserror::Error)]
#[error("não foi possível ler {}", path.display())]
pub struct SurveyError {
    path: PathBuf,
    source: io::Error,
}

/// Situação de todas as skills do catálogo e do registro, em todos os destinos.
#[derive(Debug, Clone, Default)]
pub struct Survey(BTreeMap<(SkillName, Destination), Entry>);

impl Survey {
    /// Sem catálogo (por exemplo, sem internet), considera só o que está registrado.
    pub fn new(
        location: &Location,
        state: &State,
        catalog: Option<&Catalog>,
    ) -> Result<Self, SurveyError> {
        let recorded = state
            .installations()
            .iter()
            .filter(|i| i.scope == location.scope)
            .map(|i| &i.skill);
        let skills: BTreeSet<_> = catalog
            .into_iter()
            .flat_map(|c| c.skills.keys())
            .chain(recorded)
            .collect();
        let mut entries = BTreeMap::new();
        for skill in skills {
            for destination in Destination::ALL {
                let path = location.skill_dir(skill, destination);
                let disk = OnDisk::read(&path).map_err(|source| SurveyError { path, source })?;
                let status = Status::of(
                    &disk,
                    state
                        .get(skill, destination, &location.scope)
                        .map(|i| &i.hash),
                    catalog.and_then(|c| c.skills.get(skill)).map(|s| &s.hash),
                    catalog.is_some(),
                );
                entries.insert((skill.clone(), destination), Entry { status, disk });
            }
        }
        Ok(Self(entries))
    }

    pub fn get(&self, skill: &SkillName, destination: Destination) -> Option<&Entry> {
        self.0.get(&(skill.clone(), destination))
    }

    pub fn iter(&self) -> impl Iterator<Item = (&SkillName, Destination, &Entry)> {
        self.0.iter().map(|((s, d), entry)| (s, *d, entry))
    }

    /// Lugares em uma das situações informadas.
    pub fn with_status(&self, wanted: &[Status]) -> Vec<(SkillName, Destination)> {
        self.iter()
            .filter(|(_, _, entry)| wanted.contains(&entry.status))
            .map(|(skill, destination, _)| (skill.clone(), destination))
            .collect()
    }
}

/// Cópia de uma skill do catálogo em uma pasta antiga.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyCopy {
    pub skill: SkillName,
    /// Uma das [`LEGACY_DIRS`].
    pub dir: &'static str,
    pub disk: OnDisk,
}

/// As pastas antigas só existem no escopo global.
pub fn find_legacy(location: &Location, catalog: &Catalog) -> Vec<LegacyCopy> {
    if location.scope != Scope::Global {
        return Vec::new();
    }
    let home = &location.home;
    let current: Vec<_> = Destination::ALL
        .into_iter()
        .filter_map(|d| d.skills_dir(home, &Scope::Global).canonicalize().ok())
        .collect();
    LEGACY_DIRS
        .into_iter()
        // A pasta antiga pode ser um link para uma atual. Nesse caso não há duplicata.
        .filter(|dir| {
            home.join(dir)
                .canonicalize()
                .is_ok_and(|real| !current.contains(&real))
        })
        .flat_map(|dir| catalog.skills.keys().map(move |skill| (dir, skill)))
        .filter_map(|(dir, skill)| {
            let disk = OnDisk::read(&home.join(dir).join(skill.as_str())).ok()?;
            (disk != OnDisk::Nothing).then(|| LegacyCopy {
                skill: skill.clone(),
                dir,
                disk,
            })
        })
        .collect()
}
