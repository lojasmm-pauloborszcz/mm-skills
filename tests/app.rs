//! O fluxo completo, com respostas prontas no lugar do terminal.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use mm_skills::app::{self, AppError, Environment};
use mm_skills::catalog::{Catalog, Manifest, Skill, SkillFile, SkillName};
use mm_skills::hash::ContentHash;
use mm_skills::tui::{Mark, MultiSelect, Select, Ui, UiError};
use tempfile::TempDir;

/// Uma resposta: rótulos das opções a marcar.
type Answer = &'static [&'static str];

struct FakeUi {
    answers: VecDeque<(&'static str, Answer)>,
    log: String,
}

impl FakeUi {
    fn next(&mut self, question: &str) -> Result<Answer, UiError> {
        self.log.push_str(&format!("? {question}\n"));
        match self.answers.pop_front() {
            Some((expected, answer)) => {
                assert_eq!(question, expected, "{}", self.log);
                Ok(answer)
            }
            None => Err(UiError::Cancelled),
        }
    }
}

impl Ui for FakeUi {
    fn intro(&mut self) -> Result<(), UiError> {
        Ok(())
    }

    fn say(&mut self, mark: Mark, title: &str, details: &[String]) -> Result<(), UiError> {
        self.log
            .push_str(&format!("{mark:?}: {title} | {}\n", details.join("; ")));
        Ok(())
    }

    fn select(&mut self, prompt: Select) -> Result<usize, UiError> {
        let answer = self.next(&prompt.question)?;
        let found = prompt.choices.iter().position(|c| c.label == answer[0]);
        Ok(found.unwrap_or_else(|| panic!("sem {answer:?} em {prompt:?}")))
    }

    fn multi_select(&mut self, prompt: MultiSelect) -> Result<Vec<usize>, UiError> {
        let answer = self.next(&prompt.question)?;
        for choice in &prompt.choices {
            self.log
                .push_str(&format!("  - {} ({})\n", choice.label, choice.hint));
        }
        let labels: Vec<_> = prompt.choices.iter().map(|c| c.label.as_str()).collect();
        assert!(answer.iter().all(|a| labels.contains(a)), "{labels:?}");
        Ok((0..labels.len())
            .filter(|&i| answer.contains(&labels[i]))
            .collect())
    }

    fn busy(&mut self, _: &str, _: bool, work: &mut (dyn FnMut() + Send)) -> Result<(), UiError> {
        work();
        Ok(())
    }

    fn outro(&mut self, text: &str) -> Result<(), UiError> {
        self.log.push_str(&format!("Fim: {text}\n"));
        Ok(())
    }
}

struct World {
    _tmp: TempDir,
    environment: Environment,
}

impl World {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        fs::create_dir_all(home.join(".claude")).unwrap();
        Self {
            environment: Environment {
                current_dir: home.clone(),
                data: tmp.path().join("dados"),
                home,
                path: None,
                windows_users: None,
            },
            _tmp: tmp,
        }
    }

    fn run(
        &self,
        catalog: Result<Catalog, String>,
        answers: &[(&'static str, Answer)],
    ) -> (Result<bool, AppError>, String) {
        let mut ui = FakeUi {
            answers: answers.iter().copied().collect(),
            log: String::new(),
        };
        let result = app::run(&mut ui, &self.environment, "teste", &|| catalog.clone());
        (result, ui.log)
    }

    /// Executa até o fim, usando todas as respostas.
    fn finish(&self, catalog: Catalog, answers: &[(&'static str, Answer)]) -> String {
        let (result, log) = self.run(Ok(catalog), answers);
        assert!(result.unwrap(), "{log}");
        assert_eq!(log.matches("? ").count(), answers.len(), "{log}");
        log
    }

    fn file(&self, path: &str) -> PathBuf {
        self.environment.home.join(path)
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.file(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
}

fn catalog(version: &str) -> Catalog {
    let name = |text: &str| text.parse::<SkillName>().unwrap();
    let skill = |dependencies: &[&str]| {
        let file = SkillFile {
            bytes: version.into(),
            executable: false,
        };
        Skill {
            description: "Faz algo.".into(),
            manifest: Manifest {
                dependencies: dependencies.iter().map(|d| name(d)).collect(),
                ..Manifest::default()
            },
            hash: ContentHash::of_files([("SKILL.md", version.as_bytes())]),
            files: BTreeMap::from([("SKILL.md".into(), file)]),
        }
    };
    Catalog {
        commit: "abc".into(),
        skills: [(name("base"), skill(&[])), (name("app"), skill(&["base"]))].into(),
        problems: Vec::new(),
    }
}

const TASK: &str = "O que você quer fazer?";
const PICK: &str = "Quais skills instalar?";
const TOOLS: &str = "Em quais ferramentas instalar?";
const GO: &str = "Continuar?";
const INSTALL_APP: [(&str, Answer); 3] =
    [(PICK, &["app"]), (TOOLS, &["Claude Code"]), (GO, &["Sim"])];

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn first_install_goes_straight_to_the_skills() {
    let world = World::new();
    let log = world.finish(catalog("1"), &INSTALL_APP);
    assert!(log.contains("Instalar base em .agents/skills; Instalar app em .agents/skills"));
    assert!(log.contains("4 alterações concluídas"));
    for folder in [".agents", ".claude"] {
        assert_eq!(
            read(world.file(&format!("{folder}/skills/app/SKILL.md"))),
            "1"
        );
    }
}

#[test]
fn asks_right_away_and_mentions_windows_only_at_the_end() {
    let mut world = World::new();
    world.write("Users/ana/.codex/config", "");
    world.environment.windows_users = Some(world.file("Users"));
    let log = world.finish(catalog("1"), &INSTALL_APP);
    assert!(log.starts_with("? "), "{log}");
    let done = log.find("alterações concluídas").unwrap();
    assert!(log.find("Há ferramentas também no Windows").unwrap() > done);
}

#[test]
fn updates_only_what_is_installed() {
    let world = World::new();
    world.finish(catalog("1"), &INSTALL_APP);
    world.finish(
        catalog("2"),
        &[
            (TASK, &["Atualizar skills"]),
            ("Quais skills atualizar?", &["app", "base"]),
            (GO, &["Sim"]),
        ],
    );
    assert_eq!(read(world.file(".claude/skills/base/SKILL.md")), "2");
}

#[test]
fn saying_no_or_cancelling_changes_nothing() {
    let world = World::new();
    let answers = [(PICK, INSTALL_APP[0].1), (TOOLS, &[]), (GO, &["Não"])];
    let log = world.finish(catalog("1"), &answers);
    assert!(log.contains("Fim: Nada foi alterado"));
    let (result, _) = world.run(Ok(catalog("1")), &answers[..2]);
    assert!(matches!(result, Err(AppError::Ui(UiError::Cancelled))));
    assert!(!world.file(".agents").exists());
}

#[test]
fn edited_skill_can_be_kept_or_restored() {
    let world = World::new();
    world.finish(catalog("1"), &INSTALL_APP);
    world.write(".agents/skills/app/SKILL.md", "minha");
    world.write(".agents/skills/base/SKILL.md", "minha");
    let log = world.finish(
        catalog("1"),
        &[
            (TASK, &["Instalar skills"]),
            (PICK, &["app"]),
            (TOOLS, &[]),
            ("O que fazer com elas?", &["Manter como estão"]),
        ],
    );
    assert!(log.contains("app (editada)"), "{log}");
    assert_eq!(read(world.file(".agents/skills/app/SKILL.md")), "minha");

    // Só a skill escolhida é restaurada, não a dependência também editada.
    let log = world.finish(
        catalog("1"),
        &[
            (TASK, &["Restaurar versão do catálogo"]),
            ("Quais skills restaurar?", &["app"]),
            (GO, &["Sim"]),
        ],
    );
    assert!(log.contains("Backup em"));
    assert_eq!(read(world.file(".agents/skills/app/SKILL.md")), "1");
    assert_eq!(read(world.file(".agents/skills/base/SKILL.md")), "minha");
}

#[test]
fn offers_to_archive_old_copies() {
    let world = World::new();
    world.write(".codex/skills/base/SKILL.md", "antiga");
    let log = world.finish(
        catalog("1"),
        &[
            (PICK, &["base"]),
            (TOOLS, &[]),
            ("Mover as cópias antigas para o backup?", &["Não"]),
            (GO, &["Sim"]),
        ],
    );
    assert!(log.contains("base em .codex/skills"));
    assert!(world.file(".codex/skills/base").exists());

    world.finish(
        catalog("1"),
        &[
            (TASK, &["Arquivar cópias em pastas antigas"]),
            (GO, &["Sim"]),
        ],
    );
    assert!(!world.file(".codex/skills/base").exists());
}

#[test]
fn warns_before_removing_a_dependency() {
    let world = World::new();
    world.finish(catalog("1"), &INSTALL_APP);
    let log = world.finish(
        catalog("1"),
        &[
            (TASK, &["Remover skills"]),
            ("Quais skills remover?", &["base"]),
            (GO, &["Sim"]),
        ],
    );
    assert!(log.contains("base é usada por app"));
    assert!(!world.file(".agents/skills/base").exists());
    assert!(world.file(".agents/skills/app").exists());
}

#[test]
fn offline_still_removes() {
    let world = World::new();
    let offline = || Err("sem rede".to_owned());
    let (result, log) = world.run(offline(), &[]);
    assert!(result.unwrap() && log.contains("Nada para fazer"), "{log}");

    world.finish(catalog("1"), &INSTALL_APP);
    let answers: [(_, Answer); 2] = [("Quais skills remover?", &["app"]), (GO, &["Sim"])];
    let (result, log) = world.run(offline(), &answers);
    assert!(result.unwrap(), "{log}");
    assert!(!world.file(".agents/skills/app").exists());
}

#[test]
fn asks_the_scope_only_inside_a_project() {
    let mut world = World::new();
    world.write("projeto/.git/HEAD", "");
    world.write("projeto/src/a", "");
    world.environment.current_dir = world.file("projeto/src");
    world.finish(
        catalog("1"),
        &[
            ("Onde você quer gerenciar as skills?", &["Só neste projeto"]),
            (PICK, &["base"]),
            (TOOLS, &[]),
            (GO, &["Sim"]),
        ],
    );
    assert!(world.file("projeto/.agents/skills/base/SKILL.md").exists());
    assert!(!world.file(".agents").exists());
}

#[test]
fn reports_failures() {
    let world = World::new();
    world.write(".agents", "arquivo no lugar da pasta");
    let answers: [(_, Answer); 3] = [(PICK, &["base"]), (TOOLS, &[]), (GO, &["Sim"])];
    let (result, log) = world.run(Ok(catalog("1")), &answers);
    assert!(!result.unwrap(), "{log}");
    assert!(log.contains("Error: Não foi possível concluir"), "{log}");
}
