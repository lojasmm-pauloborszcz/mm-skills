//! Instala, atualiza e remove skills.
//!
//! [`Plan`] calcula o que será feito sem gravar nada, para ser mostrado à pessoa.
//! [`apply`] executa o plano e confere, antes de cada operação, se o disco ainda está
//! como o plano supôs.

mod files;

use std::collections::BTreeSet;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use crate::agents::{Destination, Scope};
use crate::catalog::{Catalog, MissingDependency, SkillName, System};
use crate::state::{Installation, State, StateError};
use crate::status::{LegacyCopy, Location, OnDisk, Status, Survey};
use files::Backups;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Place {
    Destination(Destination),
    /// Uma das [`crate::agents::LEGACY_DIRS`].
    Legacy(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Install,
    Update,
    /// Troca pela versão do catálogo e guarda a atual no backup.
    Replace,
    /// Passa a gerenciar uma cópia idêntica, sem gravar nela.
    Adopt,
    Remove,
    /// Tira do lugar e guarda no backup.
    Archive,
    /// Esquece uma skill que já foi apagada.
    Forget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operation {
    pub skill: SkillName,
    pub place: Place,
    pub action: Action,
    expected: OnDisk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    Edited,
    Conflicting,
    UnsupportedSystem,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub skill: SkillName,
    pub destination: Destination,
    pub reason: SkipReason,
}

/// O que fazer com cópias diferentes do catálogo que o app não pode atualizar sozinho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnConflict {
    Keep,
    Replace,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub operations: Vec<Operation>,
    pub skipped: Vec<Skipped>,
}

impl Plan {
    /// Leva as skills e suas dependências aos destinos. Também serve para atualizar
    /// e restaurar, conforme a situação de cada uma.
    pub fn install<'a>(
        survey: &Survey,
        catalog: &Catalog,
        targets: impl IntoIterator<Item = (&'a SkillName, Destination)>,
        on_conflict: OnConflict,
    ) -> Result<Self, MissingDependency> {
        let mut plan = Self::default();
        let mut seen = BTreeSet::new();
        for (skill, destination) in targets {
            for name in catalog.with_dependencies([skill])? {
                if seen.insert((name.clone(), destination)) {
                    plan.add_install(survey, catalog, name, destination, on_conflict);
                }
            }
        }
        Ok(plan)
    }

    fn add_install(
        &mut self,
        survey: &Survey,
        catalog: &Catalog,
        skill: SkillName,
        destination: Destination,
        on_conflict: OnConflict,
    ) {
        let Some((entry, source)) = survey
            .get(&skill, destination)
            .zip(catalog.skills.get(&skill))
        else {
            return;
        };
        let conflict = |reason| match on_conflict {
            OnConflict::Keep => Err(reason),
            OnConflict::Replace => Ok(Action::Replace),
        };
        let decision = match entry.status {
            Status::Installed | Status::Retired => return,
            _ if !source.manifest.supports(System::CURRENT) => Err(SkipReason::UnsupportedSystem),
            Status::New | Status::Deleted => Ok(Action::Install),
            Status::Outdated => Ok(Action::Update),
            Status::Adoptable => Ok(Action::Adopt),
            Status::Edited => conflict(SkipReason::Edited),
            Status::Conflicting => conflict(SkipReason::Conflicting),
        };
        match decision {
            Ok(action) => self.operations.push(Operation {
                skill,
                place: Place::Destination(destination),
                action,
                expected: entry.disk.clone(),
            }),
            Err(reason) => self.skipped.push(Skipped {
                skill,
                destination,
                reason,
            }),
        }
    }

    /// Remove skills gerenciadas pelo app. As editadas vão para o backup.
    pub fn remove<'a>(
        survey: &Survey,
        targets: impl IntoIterator<Item = (&'a SkillName, Destination)>,
    ) -> Self {
        let operations = targets
            .into_iter()
            .filter_map(|(skill, destination)| {
                let entry = survey.get(skill, destination)?;
                let action = match entry.status {
                    Status::Installed | Status::Outdated | Status::Retired => Action::Remove,
                    Status::Edited => Action::Archive,
                    Status::Deleted => Action::Forget,
                    Status::New | Status::Adoptable | Status::Conflicting => return None,
                };
                Some(Operation {
                    skill: skill.clone(),
                    place: Place::Destination(destination),
                    action,
                    expected: entry.disk.clone(),
                })
            })
            .collect();
        Self {
            operations,
            skipped: Vec::new(),
        }
    }

    /// Cópias antigas que ficarão sobrando, pois a skill estará na pasta compartilhada.
    pub fn replaceable<'a>(
        &self,
        survey: &Survey,
        legacy: &'a [LegacyCopy],
    ) -> Vec<&'a LegacyCopy> {
        let shared = Destination::Shared;
        legacy
            .iter()
            .filter(|copy| {
                let installed = survey
                    .get(&copy.skill, shared)
                    .is_some_and(|e| e.status == Status::Installed);
                installed
                    || self
                        .operations
                        .iter()
                        .any(|op| op.skill == copy.skill && op.place == Place::Destination(shared))
            })
            .collect()
    }

    /// Acrescenta a ida das cópias antigas para o backup, depois das instalações.
    pub fn archive_legacy<'a>(&mut self, copies: impl IntoIterator<Item = &'a LegacyCopy>) {
        self.operations
            .extend(copies.into_iter().map(|copy| Operation {
                skill: copy.skill.clone(),
                place: Place::Legacy(copy.dir),
                action: Action::Archive,
                expected: copy.disk.clone(),
            }));
    }
}

/// Skills instaladas no destino que dependem de `skill`.
pub fn dependents(
    survey: &Survey,
    catalog: &Catalog,
    skill: &SkillName,
    destination: Destination,
) -> Vec<SkillName> {
    survey
        .iter()
        .filter(|(_, d, entry)| {
            *d == destination && !matches!(entry.status, Status::New | Status::Deleted)
        })
        .filter(|(name, _, _)| {
            catalog
                .skills
                .get(*name)
                .is_some_and(|s| s.manifest.dependencies.contains(skill))
        })
        .map(|(name, _, _)| name.clone())
        .collect()
}

#[derive(Debug, thiserror::Error)]
pub enum ApplyError {
    #[error("o mm-skills já está aberto em outro terminal")]
    AlreadyRunning,
    #[error("não foi possível preparar {}", path.display())]
    Data { path: PathBuf, source: io::Error },
    #[error(transparent)]
    State(#[from] StateError),
}

#[derive(Debug, thiserror::Error)]
pub enum OperationError {
    #[error("os arquivos mudaram depois do resumo")]
    Changed,
    #[error("a skill não está mais no catálogo")]
    NotInCatalog,
    #[error("a cópia antiga foi mantida porque a instalação falhou")]
    InstallFailed,
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    State(#[from] StateError),
}

#[derive(Debug)]
pub struct Outcome {
    pub operation: Operation,
    /// Caminho do backup, quando houver.
    pub result: Result<Option<PathBuf>, OperationError>,
}

/// Executa o plano. Uma falha não interrompe as demais operações.
///
/// `catalog` só é necessário para instalar. Sem ele, dá para remover sem internet.
pub fn apply(
    location: &Location,
    catalog: Option<&Catalog>,
    plan: &Plan,
) -> Result<Vec<Outcome>, ApplyError> {
    let _lock = lock(&location.data)?;
    // Lido depois da trava, para não perder o que outra instância gravou.
    let mut executor = Executor {
        location,
        catalog,
        state: State::load(&location.data)?.state,
        backups: Backups::new(&location.data),
    };
    let mut failed = BTreeSet::new();
    let mut outcomes = Vec::with_capacity(plan.operations.len());
    for operation in &plan.operations {
        let is_legacy = matches!(operation.place, Place::Legacy(_));
        let result = if is_legacy && failed.contains(&operation.skill) {
            Err(OperationError::InstallFailed)
        } else {
            executor.run(operation)
        };
        if result.is_err() {
            failed.insert(operation.skill.clone());
        }
        outcomes.push(Outcome {
            operation: operation.clone(),
            result,
        });
    }
    Ok(outcomes)
}

/// A trava é liberada quando o arquivo é fechado, mesmo se o app for encerrado à força.
fn lock(data: &Path) -> Result<File, ApplyError> {
    let path = data.join("trava");
    let open = || {
        fs::create_dir_all(data)?;
        File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
    };
    let file = open().map_err(|source| ApplyError::Data {
        path: path.clone(),
        source,
    })?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(ApplyError::AlreadyRunning),
        Err(TryLockError::Error(source)) => Err(ApplyError::Data { path, source }),
    }
}

struct Executor<'a> {
    location: &'a Location,
    catalog: Option<&'a Catalog>,
    state: State,
    backups: Backups,
}

impl Executor<'_> {
    fn run(&mut self, operation: &Operation) -> Result<Option<PathBuf>, OperationError> {
        let Operation {
            skill,
            place,
            action,
            expected,
        } = operation;
        let (path, label) = match place {
            Place::Destination(d) => (self.location.skill_dir(skill, *d), d.relative_dir()),
            Place::Legacy(dir) => (self.location.home.join(dir).join(skill.as_str()), *dir),
        };
        let found = OnDisk::read(&path)?;
        let backup = match action {
            Action::Install | Action::Update | Action::Replace | Action::Adopt => {
                let catalog = self.catalog.ok_or(OperationError::NotInCatalog)?;
                let source = catalog
                    .skills
                    .get(skill)
                    .ok_or(OperationError::NotInCatalog)?;
                let mut backup = None;
                // Já pode estar pronta se um destino for um link para outro.
                if !found.is(&source.hash) {
                    if found != *expected {
                        return Err(OperationError::Changed);
                    }
                    if *action == Action::Replace {
                        backup = Some(self.backups.save(&path, label)?);
                    }
                    files::replace(&path, source)?;
                }
                if let Place::Destination(destination) = *place {
                    self.state.record(Installation {
                        skill: skill.clone(),
                        destination,
                        scope: self.location.scope.clone(),
                        commit: catalog.commit.clone(),
                        hash: source.hash.clone(),
                    });
                }
                backup
            }
            Action::Remove | Action::Archive | Action::Forget => {
                let mut backup = None;
                if found != OnDisk::Nothing {
                    if found != *expected {
                        return Err(OperationError::Changed);
                    }
                    if *action == Action::Archive {
                        backup = Some(self.backups.save(&path, label)?);
                    }
                    files::remove(&path)?;
                }
                if let Place::Destination(destination) = *place {
                    self.state.forget(skill, destination, &self.location.scope);
                }
                backup
            }
        };
        // A cada operação, para que uma interrupção não perca o que já foi feito.
        self.state.save(&self.location.data)?;
        Ok(backup)
    }
}
