//! Ferramentas de codificação, como detectá-las e onde cada uma lê skills.

use std::ffi::OsStr;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tool {
    ClaudeCode,
    Codex,
    Cursor,
    Antigravity,
    GeminiCli,
    Copilot,
    OpenCode,
}

impl Tool {
    pub const ALL: [Self; 7] = [
        Self::ClaudeCode,
        Self::Codex,
        Self::Cursor,
        Self::Antigravity,
        Self::GeminiCli,
        Self::Copilot,
        Self::OpenCode,
    ];

    /// Pasta em que o app instala skills para esta ferramenta.
    pub fn destination(self) -> Destination {
        match self {
            Self::ClaudeCode => Destination::ClaudeCode,
            Self::Antigravity => Destination::Antigravity,
            Self::Codex | Self::Cursor | Self::GeminiCli | Self::Copilot | Self::OpenCode => {
                Destination::Shared
            }
        }
    }

    fn commands(self) -> &'static [&'static str] {
        match self {
            Self::ClaudeCode => &["claude"],
            Self::Codex => &["codex"],
            Self::Cursor => &["cursor", "cursor-agent"],
            Self::Antigravity => &["agy", "antigravity"],
            Self::GeminiCli => &["gemini"],
            Self::Copilot => &["copilot"],
            Self::OpenCode => &["opencode"],
        }
    }

    /// Caminhos que a ferramenta cria na home. O Antigravity também usa `.gemini`,
    /// por isso a pasta sozinha não indica o Gemini CLI.
    fn markers(self) -> &'static [&'static str] {
        match self {
            Self::ClaudeCode => &[".claude"],
            Self::Codex => &[".codex"],
            Self::Cursor => &[".cursor"],
            Self::Antigravity => &[
                ".gemini/antigravity",
                ".gemini/antigravity-cli",
                ".gemini/config",
            ],
            Self::GeminiCli => &[".gemini/settings.json"],
            Self::Copilot => &[".copilot"],
            Self::OpenCode => &[".config/opencode"],
        }
    }

    fn has_marker(self, home: &Path) -> bool {
        self.markers().iter().any(|m| home.join(m).exists())
    }
}

impl fmt::Display for Tool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
            Self::Antigravity => "Antigravity",
            Self::GeminiCli => "Gemini CLI",
            Self::Copilot => "GitHub Copilot",
            Self::OpenCode => "OpenCode",
        })
    }
}

/// Pasta que recebe skills. Várias ferramentas podem ler a mesma.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Destination {
    Shared,
    ClaudeCode,
    Antigravity,
}

impl Destination {
    pub const ALL: [Self; 3] = [Self::Shared, Self::ClaudeCode, Self::Antigravity];

    /// Pasta de skills no escopo, ou `None` se o destino não existir nele.
    /// Em projetos, o Antigravity usa a pasta compartilhada.
    pub fn skills_dir(self, home: &Path, scope: &Scope) -> Option<PathBuf> {
        let relative = match (self, scope) {
            (Self::Shared, _) => ".agents/skills",
            (Self::ClaudeCode, _) => ".claude/skills",
            (Self::Antigravity, Scope::Global) => ".gemini/config/skills",
            (Self::Antigravity, Scope::Project(_)) => return None,
        };
        Some(match scope {
            Scope::Global => home.join(relative),
            Scope::Project(root) => root.join(relative),
        })
    }
}

impl fmt::Display for Destination {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Shared => "Compartilhada",
            Self::ClaudeCode => "Claude Code",
            Self::Antigravity => "Antigravity",
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Scope {
    #[default]
    Global,
    /// Raiz absoluta do projeto.
    Project(PathBuf),
}

/// Ferramentas com comando no `path` ou configuração na `home`.
pub fn detect(home: &Path, path: Option<&OsStr>) -> Vec<Tool> {
    Tool::ALL
        .into_iter()
        .filter(|tool| {
            tool.has_marker(home) || tool.commands().iter().any(|c| has_command(c, path))
        })
        .collect()
}

/// Procura um comando do próprio sistema. No WSL, o PATH inclui programas do Windows,
/// que usam outra home e não leem as skills instaladas aqui.
pub fn has_command(command: &str, path: Option<&OsStr>) -> bool {
    which::which_in_all(command, path, "")
        .is_ok_and(|mut found| found.any(|p| cfg!(windows) || !is_windows_mount(&p)))
}

fn is_windows_mount(path: &Path) -> bool {
    let mut parts = path.components().skip(1);
    parts.next() == Some(Component::Normal("mnt".as_ref()))
        && matches!(parts.next(), Some(Component::Normal(drive)) if drive.len() == 1)
}

/// No WSL, ferramentas configuradas no Windows. Serve só para avisar a pessoa.
/// `users` costuma ser `/mnt/c/Users`.
pub fn detect_windows_side(users: &Path) -> Vec<Tool> {
    let Ok(entries) = users.read_dir() else {
        return Vec::new();
    };
    let homes: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    Tool::ALL
        .into_iter()
        .filter(|tool| homes.iter().any(|home| tool.has_marker(home)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn detects_by_marker() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join(".codex")).unwrap();
        fs::create_dir_all(home.path().join(".config/opencode")).unwrap();
        assert_eq!(detect(home.path(), None), [Tool::Codex, Tool::OpenCode]);
    }

    #[test]
    fn antigravity_folder_is_not_gemini_cli() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join(".gemini/config")).unwrap();
        assert_eq!(detect(home.path(), None), [Tool::Antigravity]);
        fs::write(home.path().join(".gemini/settings.json"), "{}").unwrap();
        assert_eq!(
            detect(home.path(), None),
            [Tool::Antigravity, Tool::GeminiCli]
        );
    }

    #[test]
    fn detects_by_command() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join(if cfg!(windows) {
            "claude.exe"
        } else {
            "claude"
        });
        fs::write(&file, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let home = tmp.path().join("home");
        assert_eq!(
            detect(&home, Some(tmp.path().as_os_str())),
            [Tool::ClaudeCode]
        );
    }

    #[cfg(unix)]
    #[test]
    fn recognizes_windows_programs_in_wsl_path() {
        assert!(is_windows_mount(Path::new("/mnt/c/Users/x/bin/codex")));
        assert!(!is_windows_mount(Path::new("/mnt/dados/bin/codex")));
        assert!(!is_windows_mount(Path::new("/usr/bin/codex")));
    }

    #[test]
    fn detects_tools_on_the_windows_side() {
        let users = tempfile::tempdir().unwrap();
        fs::create_dir_all(users.path().join("ana/.cursor")).unwrap();
        assert_eq!(detect_windows_side(users.path()), [Tool::Cursor]);
        assert!(detect_windows_side(&users.path().join("nada")).is_empty());
    }

    #[test]
    fn antigravity_uses_the_shared_folder_in_projects() {
        let home = Path::new("casa");
        let project = Scope::Project("proj".into());
        assert_eq!(
            Destination::Antigravity.skills_dir(home, &Scope::Global),
            Some(home.join(".gemini/config/skills"))
        );
        assert_eq!(Destination::Antigravity.skills_dir(home, &project), None);
        assert_eq!(
            Destination::Shared.skills_dir(home, &project),
            Some(Path::new("proj").join(".agents/skills"))
        );
    }
}
