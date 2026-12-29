//! Pastas usadas pelo app. São sempre recebidas por parâmetro pelos outros módulos,
//! para que os testes nunca toquem na home real.

use std::path::{Path, PathBuf};

use directories::BaseDirs;

const APP: &str = "mm-skills";

#[derive(Debug, Clone)]
pub struct Paths {
    pub home: PathBuf,
    /// Registro e backups, fora das pastas lidas pelas ferramentas.
    pub data: PathBuf,
    pub config_file: PathBuf,
}

impl Paths {
    /// Pastas do usuário atual, ou `None` se o sistema não informar a home.
    pub fn from_system() -> Option<Self> {
        let base = BaseDirs::new()?;
        Some(Self {
            home: base.home_dir().to_path_buf(),
            data: base.data_local_dir().join(APP),
            config_file: base.config_dir().join(APP).join("config.toml"),
        })
    }
}

/// Raiz do projeto: a pasta mais próxima com `.git` ou, sem Git, a própria pasta.
pub fn project_root(current: &Path) -> &Path {
    current
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .unwrap_or(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_root_is_the_nearest_git_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let inner = tmp.path().join("repo/src/a");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::create_dir(tmp.path().join("repo/.git")).unwrap();
        assert_eq!(project_root(&inner), tmp.path().join("repo"));
    }

    #[test]
    fn worktrees_have_a_git_file() {
        let tmp = tempfile::tempdir().unwrap();
        let inner = tmp.path().join("src");
        std::fs::create_dir(&inner).unwrap();
        std::fs::write(tmp.path().join(".git"), "gitdir: x").unwrap();
        assert_eq!(project_root(&inner), tmp.path());
    }
}
