//! Fluxo de uso: da leitura do catálogo ao resultado das operações.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::PathBuf;

use crate::agents::{self, Destination, Scope, Tool};
use crate::catalog::{Catalog, MissingDependency, SkillName, System};
use crate::install::{
    self, Action, ApplyError, OnConflict, Operation, Outcome, Place, Plan, SkipReason, Skipped,
};
use crate::paths::project_root;
use crate::requirements;
use crate::state::{State, StateError};
use crate::status::{LegacyCopy, Location, Status, Survey, SurveyError, find_legacy};
use crate::tui::{Choice, Mark, MultiSelect, Pinned, Select, Ui, UiError};

type Target = (SkillName, Destination);

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error(transparent)]
    Ui(#[from] UiError),
    #[error(transparent)]
    State(#[from] StateError),
    #[error("{error}: {}", source_text(error))]
    Survey {
        #[from]
        error: SurveyError,
    },
    #[error(transparent)]
    Dependency(#[from] MissingDependency),
    #[error(transparent)]
    Apply(#[from] ApplyError),
}

fn source_text(error: &SurveyError) -> String {
    std::error::Error::source(error)
        .map(ToString::to_string)
        .unwrap_or_default()
}

/// O que o fluxo precisa saber do ambiente.
pub struct Environment {
    pub home: PathBuf,
    pub data: PathBuf,
    pub current_dir: PathBuf,
    pub path: Option<OsString>,
    /// Pasta de usuários do Windows, quando no WSL.
    pub windows_users: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Task {
    Install,
    Update,
    Restore,
    ArchiveLegacy,
    Remove,
}

/// Executa o app. Devolve `false` se alguma operação falhar.
pub fn run(
    ui: &mut dyn Ui,
    environment: &Environment,
    catalog_name: &str,
    fetch: &(dyn Fn() -> Result<Catalog, String> + Sync),
) -> Result<bool, AppError> {
    ui.intro()?;
    let catalog = load_catalog(ui, catalog_name, fetch)?;
    let tools = agents::detect(&environment.home, environment.path.as_deref());
    show_tools(ui, &tools, environment)?;

    let location = Location {
        home: environment.home.clone(),
        data: environment.data.clone(),
        scope: ask_scope(ui, environment)?,
    };
    let loaded = State::load(&location.data)?;
    if let Some(copy) = loaded.corrupted {
        ui.say(
            Mark::Warning,
            "O registro de instalações estava ilegível e foi reiniciado",
            &[format!("Cópia em {}", copy.display())],
        )?;
    }
    let survey = Survey::new(&location, &loaded.state, catalog.as_ref())?;
    let legacy = catalog
        .as_ref()
        .map(|c| find_legacy(&location, c))
        .unwrap_or_default();
    let session = Session {
        environment,
        location,
        catalog,
        tools,
        survey,
        legacy,
    };
    session.run(ui)
}

fn load_catalog(
    ui: &mut dyn Ui,
    name: &str,
    fetch: &(dyn Fn() -> Result<Catalog, String> + Sync),
) -> Result<Option<Catalog>, AppError> {
    ui.say(Mark::Done, &format!("Catálogo: {name}"), &[])?;
    match busy(ui, "Baixando o catálogo", false, fetch)? {
        Ok(catalog) => {
            let title = format!(
                "{} disponíveis",
                count(catalog.skills.len(), "skill", "skills")
            );
            ui.say(Mark::Done, &title, &[])?;
            if !catalog.problems.is_empty() {
                let details: Vec<_> = catalog
                    .problems
                    .iter()
                    .map(|p| format!("{}: {}", p.folder, p.reason))
                    .collect();
                ui.say(
                    Mark::Warning,
                    "Skills ignoradas por estarem com erro",
                    &details,
                )?;
            }
            Ok(Some(catalog))
        }
        Err(reason) => {
            ui.say(
                Mark::Warning,
                "Sem acesso ao catálogo. Por enquanto só dá para remover skills",
                &[reason],
            )?;
            Ok(None)
        }
    }
}

fn show_tools(ui: &mut dyn Ui, tools: &[Tool], environment: &Environment) -> Result<(), UiError> {
    if tools.is_empty() {
        ui.say(
            Mark::Warning,
            "Nenhuma ferramenta de codificação encontrada neste sistema",
            &[],
        )?;
    } else {
        ui.say(
            Mark::Done,
            &format!(
                "{} no sistema",
                count(tools.len(), "ferramenta", "ferramentas")
            ),
            &[join(tools)],
        )?;
    }
    if let Some(users) = &environment.windows_users {
        let windows = agents::detect_windows_side(users);
        if !windows.is_empty() {
            ui.say(
                Mark::Info,
                "Há ferramentas também no Windows. Para elas, abra o mm-skills no PowerShell",
                &[join(&windows)],
            )?;
        }
    }
    Ok(())
}

/// Só pergunta dentro de um projeto Git.
fn ask_scope(ui: &mut dyn Ui, environment: &Environment) -> Result<Scope, UiError> {
    let root = project_root(&environment.current_dir);
    if !root.join(".git").exists() || root == environment.home {
        return Ok(Scope::Global);
    }
    let answer = ui.select(Select {
        question: "Onde você quer gerenciar as skills?".into(),
        choices: vec![
            choice("Em todos os projetos", "recomendado"),
            choice("Só neste projeto", &root.display().to_string()),
        ],
        cursor: 0,
    })?;
    Ok(if answer == 0 {
        Scope::Global
    } else {
        Scope::Project(root.to_path_buf())
    })
}

struct Session<'a> {
    environment: &'a Environment,
    location: Location,
    catalog: Option<Catalog>,
    tools: Vec<Tool>,
    survey: Survey,
    legacy: Vec<LegacyCopy>,
}

impl Session<'_> {
    fn run(&self, ui: &mut dyn Ui) -> Result<bool, AppError> {
        let retired = self.survey.with_status(&[Status::Retired]);
        if !retired.is_empty() {
            ui.say(
                Mark::Warning,
                "Saíram do catálogo. Continuam instaladas até você remover",
                &[names(retired.iter().map(|(skill, _)| skill))],
            )?;
        }
        let Some(task) = self.ask_task(ui)? else {
            ui.outro("Nada para fazer por aqui")?;
            return Ok(true);
        };
        // Sem catálogo, a única tarefa oferecida é remover.
        let plan = match (task, &self.catalog) {
            (Task::Remove, _) | (_, None) => self.plan_remove(ui)?,
            (Task::Install, Some(catalog)) => self.plan_install(ui, catalog)?,
            (Task::Update, Some(catalog)) => self.plan_update(ui, catalog)?,
            (Task::Restore, Some(catalog)) => self.plan_restore(ui, catalog)?,
            (Task::ArchiveLegacy, Some(_)) => {
                let mut plan = Plan::default();
                plan.archive_legacy(plan.replaceable(&self.survey, &self.legacy));
                plan
            }
        };
        if plan.operations.is_empty() {
            ui.outro("Nada foi alterado: já está tudo como você escolheu")?;
            return Ok(true);
        }
        if !self.confirm(ui, &plan)? {
            ui.outro("Nada foi alterado")?;
            return Ok(true);
        }
        self.apply(ui, &plan)
    }

    fn ask_task(&self, ui: &mut dyn Ui) -> Result<Option<Task>, UiError> {
        let outdated = self.survey.with_status(&[Status::Outdated]);
        let edited = self.survey.with_status(&[Status::Edited]);
        let managed = self.survey.with_status(&MANAGED);
        let old = Plan::default()
            .replaceable(&self.survey, &self.legacy)
            .len();

        let mut tasks = Vec::new();
        if !outdated.is_empty() {
            let hint = count(distinct(&outdated), "versão nova", "versões novas");
            tasks.push((Task::Update, choice("Atualizar skills", &hint)));
        }
        if self.catalog.as_ref().is_some_and(|c| !c.skills.is_empty()) {
            tasks.push((Task::Install, choice("Instalar skills", "")));
        }
        if !edited.is_empty() && self.catalog.is_some() {
            let hint = count(distinct(&edited), "editada", "editadas");
            tasks.push((Task::Restore, choice("Restaurar versão do catálogo", &hint)));
        }
        if old > 0 {
            let hint = count(old, "cópia", "cópias");
            tasks.push((
                Task::ArchiveLegacy,
                choice("Arquivar cópias em pastas antigas", &hint),
            ));
        }
        if !managed.is_empty() {
            tasks.push((Task::Remove, choice("Remover skills", "")));
        }
        if tasks.len() <= 1 {
            return Ok(tasks.first().map(|(task, _)| *task));
        }
        let answer = ui.select(Select {
            question: "O que você quer fazer?".into(),
            choices: tasks.iter().map(|(_, choice)| choice.clone()).collect(),
            cursor: 0,
        })?;
        Ok(Some(tasks[answer].0))
    }

    fn plan_install(&self, ui: &mut dyn Ui, catalog: &Catalog) -> Result<Plan, AppError> {
        let (supported, other): (Vec<_>, Vec<_>) = catalog
            .skills
            .iter()
            .partition(|(_, skill)| skill.manifest.supports(System::CURRENT));
        if !other.is_empty() {
            let list = names(other.iter().map(|(name, _)| *name));
            ui.say(Mark::Info, "Indisponíveis neste sistema", &[list])?;
        }
        if supported.is_empty() {
            return Ok(Plan::default());
        }
        let picked = ui.multi_select(MultiSelect {
            question: "Quais skills instalar?".into(),
            choices: supported
                .iter()
                .map(|(name, skill)| Choice {
                    label: name.to_string(),
                    hint: self.situation(name),
                    description: skill.description.clone(),
                    selected: false,
                })
                .collect(),
            required: true,
            ..MultiSelect::default()
        })?;
        let destinations = self.ask_destinations(ui)?;
        let targets: Vec<Target> = picked
            .iter()
            .flat_map(|&i| destinations.iter().map(move |d| (i, *d)))
            .map(|(i, destination)| (supported[i].0.clone(), destination))
            .collect();

        let mut plan = self.install_plan(catalog, &targets, OnConflict::Keep)?;
        let conflicts: Vec<_> = plan
            .skipped
            .iter()
            .filter(|s| s.reason != SkipReason::UnsupportedSystem)
            .map(describe_conflict)
            .collect();
        if !conflicts.is_empty() {
            ui.say(
                Mark::Warning,
                "Já existem versões diferentes das do catálogo",
                &conflicts,
            )?;
            let answer = ui.select(Select {
                question: "O que fazer com elas?".into(),
                choices: vec![
                    choice("Manter como estão", ""),
                    choice("Usar as do catálogo", "as atuais vão para o backup"),
                ],
                cursor: 0,
            })?;
            if answer == 1 {
                plan = self.install_plan(catalog, &targets, OnConflict::Replace)?;
            }
        }
        self.offer_archive(ui, &mut plan)?;
        self.show_missing_programs(ui, catalog, &plan)?;
        Ok(plan)
    }

    fn install_plan(
        &self,
        catalog: &Catalog,
        targets: &[Target],
        on_conflict: OnConflict,
    ) -> Result<Plan, MissingDependency> {
        let targets = targets.iter().map(|(skill, d)| (skill, *d));
        Plan::install(&self.survey, catalog, targets, on_conflict)
    }

    /// Texto curto com a situação da skill nos destinos em uso.
    fn situation(&self, skill: &SkillName) -> String {
        let found: Vec<_> = Destination::ALL
            .into_iter()
            .filter_map(|d| Some((d, self.survey.get(skill, d)?.status)))
            .collect();
        let has = |status| found.iter().any(|(_, s)| *s == status);
        let installed: Vec<_> = found
            .iter()
            .filter(|(_, s)| *s == Status::Installed)
            .map(|(d, _)| d.relative_dir())
            .collect();
        if has(Status::Edited) {
            "editada".into()
        } else if has(Status::Outdated) {
            "versão nova".into()
        } else if has(Status::Conflicting) {
            "já existe, diferente".into()
        } else if !installed.is_empty() {
            format!("instalada em {}", installed.join(" e "))
        } else if has(Status::Adoptable) {
            "já existe, idêntica".into()
        } else {
            "nova".into()
        }
    }

    fn ask_destinations(&self, ui: &mut dyn Ui) -> Result<Vec<Destination>, UiError> {
        let (shared, separate): (Vec<_>, Vec<_>) = Tool::ALL
            .into_iter()
            .partition(|tool| tool.destination() == Destination::Shared);
        let picked = ui.multi_select(MultiSelect {
            question: "Em quais ferramentas instalar?".into(),
            pinned: Some(Pinned {
                title: format!("Compartilhada ({})", Destination::Shared.relative_dir()),
                note: "sempre incluída".into(),
                items: shared.iter().map(ToString::to_string).collect(),
            }),
            section: "Com pasta própria".into(),
            choices: separate
                .iter()
                .map(|tool| Choice {
                    label: tool.to_string(),
                    hint: tool.destination().relative_dir().into(),
                    selected: self.tools.contains(tool),
                    ..Choice::default()
                })
                .collect(),
            required: false,
        })?;
        Ok([Destination::Shared]
            .into_iter()
            .chain(picked.into_iter().map(|i| separate[i].destination()))
            .collect())
    }

    fn offer_archive(&self, ui: &mut dyn Ui, plan: &mut Plan) -> Result<(), UiError> {
        let copies = plan.replaceable(&self.survey, &self.legacy);
        if copies.is_empty() {
            return Ok(());
        }
        let details: Vec<_> = copies
            .iter()
            .map(|c| format!("{} em {}", c.skill, c.dir))
            .collect();
        ui.say(
            Mark::Warning,
            "Há cópias em pastas antigas, que ficariam em dobro ou esconderiam as novas",
            &details,
        )?;
        let answer = ui.select(Select {
            question: "Mover as cópias antigas para o backup?".into(),
            choices: vec![choice("Sim", "recomendado"), choice("Não", "")],
            cursor: 0,
        })?;
        if answer == 0 {
            plan.archive_legacy(copies);
        }
        Ok(())
    }

    fn show_missing_programs(
        &self,
        ui: &mut dyn Ui,
        catalog: &Catalog,
        plan: &Plan,
    ) -> Result<(), UiError> {
        let mut seen = BTreeSet::new();
        let mut details = Vec::new();
        for operation in &plan.operations {
            let Some(skill) = catalog.skills.get(&operation.skill) else {
                continue;
            };
            let path = self.environment.path.as_deref();
            for (program, how) in requirements::missing(&skill.manifest, System::CURRENT, path) {
                if seen.insert(program.name.clone()) {
                    details.push(format!("{}: {how}", program.name));
                }
            }
        }
        if !details.is_empty() {
            ui.say(
                Mark::Warning,
                "Faltam programas que estas skills usam. Dá para instalar as skills mesmo assim",
                &details,
            )?;
        }
        Ok(())
    }

    fn plan_update(&self, ui: &mut dyn Ui, catalog: &Catalog) -> Result<Plan, AppError> {
        let targets = self.ask_targets(ui, "Quais skills atualizar?", &[Status::Outdated], true)?;
        let mut plan = self.install_plan(catalog, &targets, OnConflict::Keep)?;
        self.offer_archive(ui, &mut plan)?;
        self.show_missing_programs(ui, catalog, &plan)?;
        Ok(plan)
    }

    fn plan_restore(&self, ui: &mut dyn Ui, catalog: &Catalog) -> Result<Plan, AppError> {
        let targets = self.ask_targets(ui, "Quais skills restaurar?", &[Status::Edited], false)?;
        let mut plan = self.install_plan(catalog, &targets, OnConflict::Replace)?;
        // Uma dependência também editada só é trocada se foi escolhida.
        plan.operations.retain(|op| {
            op.action != Action::Replace
                || targets
                    .iter()
                    .any(|(skill, d)| op.skill == *skill && op.place == Place::Destination(*d))
        });
        Ok(plan)
    }

    fn plan_remove(&self, ui: &mut dyn Ui) -> Result<Plan, AppError> {
        let targets = self.ask_targets(ui, "Quais skills remover?", &MANAGED, false)?;
        if let Some(catalog) = &self.catalog {
            let mut details = Vec::new();
            for (skill, destination) in &targets {
                let users: Vec<_> = install::dependents(&self.survey, catalog, skill, *destination)
                    .into_iter()
                    .filter(|name| !targets.contains(&(name.clone(), *destination)))
                    .collect();
                if !users.is_empty() {
                    details.push(format!("{skill} é usada por {}", names(&users)));
                }
            }
            if !details.is_empty() {
                ui.say(Mark::Warning, "Outras skills dependem destas", &details)?;
            }
        }
        let targets = targets.iter().map(|(skill, d)| (skill, *d));
        Ok(Plan::remove(&self.survey, targets))
    }

    fn ask_targets(
        &self,
        ui: &mut dyn Ui,
        question: &str,
        statuses: &[Status],
        selected: bool,
    ) -> Result<Vec<Target>, UiError> {
        let targets = self.survey.with_status(statuses);
        let choices = targets
            .iter()
            .map(|(skill, destination)| {
                let edited = self
                    .survey
                    .get(skill, *destination)
                    .is_some_and(|e| e.status == Status::Edited);
                let folder = destination.relative_dir();
                Choice {
                    label: skill.to_string(),
                    hint: if edited {
                        format!("{folder}, editada")
                    } else {
                        folder.into()
                    },
                    selected,
                    ..Choice::default()
                }
            })
            .collect();
        let picked = ui.multi_select(MultiSelect {
            question: question.into(),
            choices,
            required: true,
            ..MultiSelect::default()
        })?;
        Ok(picked.into_iter().map(|i| targets[i].clone()).collect())
    }

    fn confirm(&self, ui: &mut dyn Ui, plan: &Plan) -> Result<bool, UiError> {
        let details: Vec<_> = plan.operations.iter().map(describe).collect();
        ui.say(Mark::Info, "Resumo", &details)?;
        let answer = ui.select(Select {
            question: "Continuar?".into(),
            choices: vec![choice("Sim", ""), choice("Não", "")],
            cursor: 0,
        })?;
        Ok(answer == 0)
    }

    fn apply(&self, ui: &mut dyn Ui, plan: &Plan) -> Result<bool, AppError> {
        let outcomes = busy(ui, "Aplicando", true, &|| {
            install::apply(&self.location, self.catalog.as_ref(), plan)
        })??;
        let (done, failed): (Vec<_>, Vec<_>) = outcomes.iter().partition(|o| o.result.is_ok());
        if !done.is_empty() {
            let title = count(done.len(), "alteração concluída", "alterações concluídas");
            let mut details: Vec<_> = done.iter().map(|o| describe(&o.operation)).collect();
            details.extend(backups(&done));
            ui.say(Mark::Done, &title, &details)?;
        }
        if !failed.is_empty() {
            let details: Vec<_> = failed
                .iter()
                .filter_map(|o| {
                    let error = o.result.as_ref().err()?;
                    Some(format!("{}: {error}", describe(&o.operation)))
                })
                .collect();
            ui.say(Mark::Error, "Não foi possível concluir", &details)?;
        }
        ui.outro(if failed.is_empty() {
            "Pronto! Abra uma nova sessão da ferramenta para ver as mudanças"
        } else {
            "Concluído com erros"
        })?;
        Ok(failed.is_empty())
    }
}

/// Situações em que a skill está no registro do app.
const MANAGED: [Status; 5] = [
    Status::Installed,
    Status::Outdated,
    Status::Edited,
    Status::Retired,
    Status::Deleted,
];

fn busy<T: Send>(
    ui: &mut dyn Ui,
    label: &str,
    protect: bool,
    work: &(dyn Fn() -> T + Sync),
) -> Result<T, UiError> {
    let mut result = None;
    ui.busy(label, protect, &mut || result = Some(work()))?;
    result.ok_or(UiError::Cancelled)
}

fn choice(label: &str, hint: &str) -> Choice {
    Choice {
        label: label.into(),
        hint: hint.into(),
        ..Choice::default()
    }
}

fn describe(operation: &Operation) -> String {
    let skill = &operation.skill;
    let folder = match operation.place {
        Place::Destination(destination) => destination.relative_dir(),
        Place::Legacy(dir) => dir,
    };
    match operation.action {
        Action::Install => format!("Instalar {skill} em {folder}"),
        Action::Update => format!("Atualizar {skill} em {folder}"),
        Action::Replace => format!("Substituir {skill} em {folder}, com backup"),
        Action::Adopt => format!("Passar a gerenciar {skill} em {folder}, sem alterar"),
        Action::Remove => format!("Remover {skill} de {folder}"),
        Action::Archive => format!("Mover {skill} de {folder} para o backup"),
        Action::Forget => format!("Esquecer {skill} em {folder}, que já foi apagada"),
    }
}

fn describe_conflict(skipped: &Skipped) -> String {
    let what = match skipped.reason {
        SkipReason::Edited => "editada depois de instalada",
        SkipReason::Conflicting | SkipReason::UnsupportedSystem => "não foi instalada pelo app",
    };
    let folder = skipped.destination.relative_dir();
    format!("{} em {folder}: {what}", skipped.skill)
}

/// Pasta de cada execução com backup, sem repetir. Veja `<dados>/backups/<momento>`.
fn backups(outcomes: &[&Outcome]) -> Vec<String> {
    let folders: BTreeSet<_> = outcomes
        .iter()
        .filter_map(|o| o.result.as_ref().ok()?.as_deref())
        .filter_map(|path| {
            path.ancestors()
                .find(|dir| dir.parent().is_some_and(|p| p.ends_with("backups")))
        })
        .collect();
    folders
        .into_iter()
        .map(|dir| format!("Backup em {}", dir.display()))
        .collect()
}

fn names<'a>(skills: impl IntoIterator<Item = &'a SkillName>) -> String {
    let unique: BTreeSet<_> = skills.into_iter().map(SkillName::as_str).collect();
    unique.into_iter().collect::<Vec<_>>().join(", ")
}

fn distinct(targets: &[Target]) -> usize {
    targets
        .iter()
        .map(|(s, _)| s)
        .collect::<BTreeSet<_>>()
        .len()
}

fn join(tools: &[Tool]) -> String {
    let names: Vec<_> = tools.iter().map(ToString::to_string).collect();
    names.join(", ")
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
