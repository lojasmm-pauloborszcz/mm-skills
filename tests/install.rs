//! Fluxos completos de instalação em uma home temporária.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use mm_skills::agents::{Destination, Scope};
use mm_skills::catalog::{Catalog, Manifest, Skill, SkillFile, SkillName, System};
use mm_skills::hash::ContentHash;
use mm_skills::install::{
    Action, OnConflict, OperationError, Outcome, Plan, SkipReason, apply, dependents,
};
use mm_skills::state::State;
use mm_skills::status::{Location, Status, Survey, find_legacy};
use tempfile::TempDir;

use Destination::{ClaudeCode, Shared};

fn name(text: &str) -> SkillName {
    text.parse().unwrap()
}

/// Catálogo com `base` e `app`, que depende de `base`.
fn catalog(version: &str) -> Catalog {
    let skill = |dependencies: &[&str]| {
        let file = |text: String, executable| SkillFile {
            bytes: text.into_bytes(),
            executable,
        };
        let files = BTreeMap::from([
            ("SKILL.md".to_owned(), file(version.to_owned(), false)),
            ("scripts/a.sh".to_owned(), file("echo".to_owned(), true)),
        ]);
        Skill {
            description: "Faz algo.".into(),
            manifest: Manifest {
                dependencies: dependencies.iter().map(|d| name(d)).collect(),
                ..Manifest::default()
            },
            hash: ContentHash::of_files(
                files.iter().map(|(p, f)| (p.as_str(), f.bytes.as_slice())),
            ),
            files,
        }
    };
    Catalog {
        commit: format!("commit-{version}"),
        skills: [(name("base"), skill(&[])), (name("app"), skill(&["base"]))].into(),
        problems: Vec::new(),
    }
}

struct World {
    _tmp: TempDir,
    location: Location,
}

impl World {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let location = Location {
            home: tmp.path().join("home"),
            data: tmp.path().join("dados"),
            scope: Scope::Global,
        };
        fs::create_dir(&location.home).unwrap();
        Self {
            _tmp: tmp,
            location,
        }
    }

    fn survey(&self, catalog: &Catalog) -> Survey {
        let state = State::load(&self.location.data).unwrap().state;
        Survey::new(&self.location, &state, Some(catalog)).unwrap()
    }

    fn status(&self, catalog: &Catalog, skill: &str, destination: Destination) -> Status {
        self.survey(catalog)
            .get(&name(skill), destination)
            .unwrap()
            .status
    }

    fn plan(&self, catalog: &Catalog, skill: &str, on_conflict: OnConflict) -> Plan {
        let targets = [(&name(skill), Shared)];
        Plan::install(&self.survey(catalog), catalog, targets, on_conflict).unwrap()
    }

    fn apply(&self, catalog: &Catalog, plan: &Plan) -> Vec<Outcome> {
        apply(&self.location, Some(catalog), plan).unwrap()
    }

    fn install(&self, catalog: &Catalog, skill: &str, on_conflict: OnConflict) -> Vec<Outcome> {
        let outcomes = self.apply(catalog, &self.plan(catalog, skill, on_conflict));
        for outcome in &outcomes {
            assert!(outcome.result.is_ok(), "{outcome:?}");
        }
        outcomes
    }

    fn main_file(&self, skill: &str) -> PathBuf {
        self.location
            .skill_dir(&name(skill), Shared)
            .join("SKILL.md")
    }

    fn write(&self, path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn actions(plan: &Plan) -> Vec<(&str, Action)> {
    plan.operations
        .iter()
        .map(|op| (op.skill.as_str(), op.action))
        .collect()
}

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn planning_writes_nothing() {
    let world = World::new();
    world.plan(&catalog("1"), "app", OnConflict::Keep);
    assert_eq!(fs::read_dir(&world.location.home).unwrap().count(), 0);
    assert!(!world.location.data.exists());
}

#[test]
fn installs_dependencies_first_and_leaves_no_leftovers() {
    let world = World::new();
    let catalog = catalog("1");
    let plan = world.plan(&catalog, "app", OnConflict::Keep);
    assert_eq!(
        actions(&plan),
        [("base", Action::Install), ("app", Action::Install)]
    );
    world.install(&catalog, "app", OnConflict::Keep);
    assert_eq!(world.status(&catalog, "app", Shared), Status::Installed);
    assert_eq!(world.status(&catalog, "app", ClaudeCode), Status::New);
    assert_eq!(read(world.main_file("app")), "1");
    let agents = world.location.home.join(".agents");
    assert_eq!(fs::read_dir(agents).unwrap().count(), 1);
    // Repetir não faz nada.
    assert_eq!(
        world.plan(&catalog, "app", OnConflict::Replace),
        Plan::default()
    );
}

#[cfg(unix)]
#[test]
fn keeps_scripts_executable() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new();
    world.install(&catalog("1"), "base", OnConflict::Keep);
    let dir = world.location.skill_dir(&name("base"), Shared);
    let mode = |file: &str| fs::metadata(dir.join(file)).unwrap().permissions().mode();
    assert_ne!(mode("scripts/a.sh") & 0o100, 0);
    assert_eq!(mode("SKILL.md") & 0o111, 0);
}

#[test]
fn updates_to_a_new_version() {
    let world = World::new();
    world.install(&catalog("1"), "base", OnConflict::Keep);
    let newer = catalog("2");
    assert_eq!(world.status(&newer, "base", Shared), Status::Outdated);
    let outcomes = world.install(&newer, "base", OnConflict::Keep);
    assert_eq!(outcomes[0].operation.action, Action::Update);
    assert_eq!(read(world.main_file("base")), "2");
    let state = State::load(&world.location.data).unwrap().state;
    assert_eq!(state.installations()[0].commit, "commit-2");
}

#[test]
fn edited_skill_is_frozen_until_restored() {
    let world = World::new();
    world.install(&catalog("1"), "base", OnConflict::Keep);
    world.write(&world.main_file("base"), "minha");
    let newer = catalog("2");
    assert_eq!(world.status(&newer, "base", Shared), Status::Edited);

    let plan = world.plan(&newer, "base", OnConflict::Keep);
    assert_eq!(actions(&plan), []);
    assert_eq!(plan.skipped[0].reason, SkipReason::Edited);

    let outcomes = world.install(&newer, "base", OnConflict::Replace);
    assert_eq!(read(world.main_file("base")), "2");
    let backup = outcomes[0].result.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(read(backup.join("SKILL.md")), "minha");
    assert!(backup.starts_with(&world.location.data));
    assert_eq!(world.status(&newer, "base", Shared), Status::Installed);
}

#[test]
fn adopts_identical_and_asks_about_different_copies() {
    let world = World::new();
    let first = catalog("1");
    world.install(&first, "base", OnConflict::Keep);
    fs::remove_dir_all(&world.location.data).unwrap();
    assert_eq!(world.status(&first, "base", Shared), Status::Adoptable);
    let outcomes = world.install(&first, "base", OnConflict::Keep);
    assert_eq!(outcomes[0].operation.action, Action::Adopt);
    assert_eq!(world.status(&first, "base", Shared), Status::Installed);

    fs::remove_dir_all(&world.location.data).unwrap();
    let newer = catalog("2");
    assert_eq!(world.status(&newer, "base", Shared), Status::Conflicting);
    let plan = world.plan(&newer, "base", OnConflict::Keep);
    assert_eq!(plan.skipped[0].reason, SkipReason::Conflicting);
    let outcomes = world.install(&newer, "base", OnConflict::Replace);
    assert!(outcomes[0].result.as_ref().unwrap().is_some());
}

#[test]
fn skill_updated_by_hand_is_adopted() {
    let world = World::new();
    world.install(&catalog("1"), "base", OnConflict::Keep);
    world.write(&world.main_file("base"), "2");
    let newer = catalog("2");
    assert_eq!(world.status(&newer, "base", Shared), Status::Adoptable);
}

#[test]
fn removes_and_archives_edited() {
    let world = World::new();
    let catalog = catalog("1");
    world.install(&catalog, "app", OnConflict::Keep);
    world.write(&world.main_file("app"), "minha");
    let survey = world.survey(&catalog);
    assert_eq!(
        dependents(&survey, &catalog, &name("base"), Shared),
        [name("app")]
    );
    let plan = Plan::remove(&survey, [(&name("base"), Shared), (&name("app"), Shared)]);
    assert_eq!(
        actions(&plan),
        [("base", Action::Remove), ("app", Action::Archive)]
    );
    // Remover funciona sem catálogo.
    let outcomes = apply(&world.location, None, &plan).unwrap();
    assert!(outcomes[0].result.as_ref().unwrap().is_none());
    let backup = outcomes[1].result.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(read(backup.join("SKILL.md")), "minha");
    assert_eq!(world.status(&catalog, "base", Shared), Status::New);
    assert_eq!(world.status(&catalog, "app", Shared), Status::New);
}

#[test]
fn never_removes_what_it_did_not_install() {
    let world = World::new();
    let catalog = catalog("1");
    world.write(&world.main_file("base"), "de outra pessoa");
    let plan = Plan::remove(&world.survey(&catalog), [(&name("base"), Shared)]);
    assert_eq!(plan, Plan::default());
}

#[test]
fn deleted_and_retired_skills() {
    let world = World::new();
    let mut catalog = catalog("1");
    world.install(&catalog, "app", OnConflict::Keep);
    fs::remove_dir_all(world.location.skill_dir(&name("base"), Shared)).unwrap();
    assert_eq!(world.status(&catalog, "base", Shared), Status::Deleted);
    let plan = Plan::remove(&world.survey(&catalog), [(&name("base"), Shared)]);
    assert_eq!(actions(&plan), [("base", Action::Forget)]);
    world.install(&catalog, "base", OnConflict::Keep);
    assert_eq!(world.status(&catalog, "base", Shared), Status::Installed);

    catalog.skills.remove(&name("app"));
    assert_eq!(world.status(&catalog, "app", Shared), Status::Retired);
}

#[test]
fn offline_shows_only_recorded_skills() {
    let world = World::new();
    world.install(&catalog("1"), "base", OnConflict::Keep);
    let state = State::load(&world.location.data).unwrap().state;
    let survey = Survey::new(&world.location, &state, None).unwrap();
    assert_eq!(
        survey.with_status(&[Status::Installed]),
        [(name("base"), Shared)]
    );
}

#[test]
fn refuses_when_files_change_after_the_plan() {
    let world = World::new();
    let catalog = catalog("1");
    let plan = world.plan(&catalog, "base", OnConflict::Keep);
    world.write(&world.main_file("base"), "surgiu agora");
    let outcomes = world.apply(&catalog, &plan);
    assert!(matches!(outcomes[0].result, Err(OperationError::Changed)));
    assert_eq!(read(world.main_file("base")), "surgiu agora");
}

#[test]
fn one_failure_does_not_stop_the_others() {
    let world = World::new();
    let catalog = catalog("1");
    // Um arquivo no lugar da pasta impede só o Claude Code.
    world.write(&world.location.home.join(".claude"), "arquivo");
    let base = name("base");
    let targets = [(&base, ClaudeCode), (&base, Shared)];
    let survey = world.survey(&catalog);
    let plan = Plan::install(&survey, &catalog, targets, OnConflict::Keep).unwrap();
    let outcomes = world.apply(&catalog, &plan);
    assert!(outcomes[0].result.is_err());
    assert!(outcomes[1].result.is_ok());
    assert_eq!(world.status(&catalog, "base", ClaudeCode), Status::New);
}

#[test]
fn project_scope_is_separate() {
    let mut world = World::new();
    let catalog = catalog("1");
    world.install(&catalog, "base", OnConflict::Keep);
    let project = world.location.home.join("projeto");
    world.location.scope = Scope::Project(project.clone());
    assert_eq!(world.status(&catalog, "base", Shared), Status::New);
    world.install(&catalog, "base", OnConflict::Keep);
    assert!(project.join(".agents/skills/base/SKILL.md").exists());
}

#[test]
fn skips_skills_for_another_system() {
    let world = World::new();
    let mut catalog = catalog("1");
    let other = if cfg!(windows) {
        System::Linux
    } else {
        System::Windows
    };
    let base = catalog.skills.get_mut(&name("base")).unwrap();
    base.manifest.systems = vec![other];
    let plan = world.plan(&catalog, "base", OnConflict::Replace);
    assert_eq!(plan.skipped[0].reason, SkipReason::UnsupportedSystem);
}

#[test]
fn archives_legacy_copies_after_installing() {
    let world = World::new();
    let catalog = catalog("1");
    let old = world.location.home.join(".codex/skills/base");
    world.write(&old.join("SKILL.md"), "antiga");
    world.write(
        &world.location.home.join(".codex/skills/minha/SKILL.md"),
        "x",
    );
    let legacy = find_legacy(&world.location, &catalog);
    assert_eq!(legacy.len(), 1);

    let survey = world.survey(&catalog);
    assert!(Plan::default().replaceable(&survey, &legacy).is_empty());
    let mut plan = world.plan(&catalog, "base", OnConflict::Keep);
    plan.archive_legacy(plan.replaceable(&survey, &legacy));
    let outcomes = world.apply(&catalog, &plan);
    let backup = outcomes[1].result.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(read(backup.join("SKILL.md")), "antiga");
    assert!(!old.exists());
    assert!(world.location.home.join(".codex/skills/minha").exists());
    assert_eq!(read(world.main_file("base")), "1");
}

#[test]
fn keeps_the_legacy_copy_when_installing_fails() {
    let world = World::new();
    let catalog = catalog("1");
    let old = world.location.home.join(".codex/skills/base/SKILL.md");
    world.write(&old, "antiga");
    let legacy = find_legacy(&world.location, &catalog);
    let mut plan = world.plan(&catalog, "base", OnConflict::Keep);
    plan.archive_legacy(&legacy);
    world.write(&world.main_file("base"), "surgiu agora");
    let outcomes = world.apply(&catalog, &plan);
    assert!(matches!(
        outcomes[1].result,
        Err(OperationError::InstallFailed)
    ));
    assert_eq!(read(&old), "antiga");
}

#[cfg(unix)]
mod links {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn legacy_link_is_removed_without_touching_its_target() {
        let world = World::new();
        let catalog = catalog("1");
        let real = world.location.home.join(".claude/skills/base");
        world.write(&real.join("SKILL.md"), "original");
        let codex = world.location.home.join(".codex/skills");
        fs::create_dir_all(&codex).unwrap();
        symlink(&real, codex.join("base")).unwrap();

        let legacy = find_legacy(&world.location, &catalog);
        let mut plan = world.plan(&catalog, "base", OnConflict::Keep);
        plan.archive_legacy(&legacy);
        let outcomes = world.apply(&catalog, &plan);
        let backup = outcomes[1].result.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(read(backup), real.to_string_lossy());
        assert!(fs::symlink_metadata(codex.join("base")).is_err());
        assert_eq!(read(real.join("SKILL.md")), "original");
    }

    #[test]
    fn replacing_a_link_keeps_its_target() {
        let world = World::new();
        let catalog = catalog("1");
        let real = world.location.home.join("codigo/base");
        world.write(&real.join("SKILL.md"), "original");
        let skills = world.location.home.join(".agents/skills");
        fs::create_dir_all(&skills).unwrap();
        symlink(&real, skills.join("base")).unwrap();
        assert_eq!(world.status(&catalog, "base", Shared), Status::Conflicting);
        world.install(&catalog, "base", OnConflict::Replace);
        assert_eq!(read(real.join("SKILL.md")), "original");
        assert_eq!(read(world.main_file("base")), "1");
    }

    #[test]
    fn folders_linked_to_each_other_are_handled_once() {
        let world = World::new();
        let catalog = catalog("1");
        let shared = world.location.home.join(".agents/skills");
        fs::create_dir_all(&shared).unwrap();
        for tool in [".claude", ".codex"] {
            fs::create_dir(world.location.home.join(tool)).unwrap();
            symlink(&shared, world.location.home.join(tool).join("skills")).unwrap();
        }
        let base = name("base");
        let targets = [(&base, Shared), (&base, ClaudeCode)];
        let survey = world.survey(&catalog);
        let plan = Plan::install(&survey, &catalog, targets, OnConflict::Keep).unwrap();
        assert!(
            world
                .apply(&catalog, &plan)
                .iter()
                .all(|o| o.result.is_ok())
        );
        assert!(find_legacy(&world.location, &catalog).is_empty());

        let plan = Plan::remove(&world.survey(&catalog), targets);
        assert!(
            world
                .apply(&catalog, &plan)
                .iter()
                .all(|o| o.result.is_ok())
        );
        assert_eq!(world.status(&catalog, "base", ClaudeCode), Status::New);
    }
}
