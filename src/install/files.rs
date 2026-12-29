//! Gravação em disco. Nenhuma função segue links simbólicos no lugar da skill.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

use tempfile::TempDir;

use crate::catalog::Skill;
use crate::hash::ContentHash;

/// Backups de uma execução, em `<dados>/backups/<momento>/<pasta de origem>/<skill>`.
pub(super) struct Backups {
    base: PathBuf,
    current: Option<PathBuf>,
}

impl Backups {
    pub(super) fn new(data: &Path) -> Self {
        Self {
            base: data.join("backups"),
            current: None,
        }
    }

    /// Copia `path` e devolve onde ficou. A pasta só é criada se houver o que guardar.
    pub(super) fn save(&mut self, path: &Path, label: &str) -> io::Result<PathBuf> {
        let root = match &self.current {
            Some(root) => root.clone(),
            None => {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default();
                let root = self.base.join(now.as_millis().to_string());
                self.current.insert(root).clone()
            }
        };
        let parent = root.join(label.trim_start_matches('.'));
        fs::create_dir_all(&parent)?;
        let name = path.file_name().unwrap_or_default();
        copy(path, &parent.join(name))
    }
}

/// Links viram arquivos `.link` com o destino, pois o Windows restringe sua criação.
fn copy(from: &Path, to: &Path) -> io::Result<PathBuf> {
    let kind = fs::symlink_metadata(from)?.file_type();
    if kind.is_symlink() {
        let mut name = to.as_os_str().to_owned();
        name.push(".link");
        fs::write(&name, fs::read_link(from)?.to_string_lossy().as_bytes())?;
        return Ok(name.into());
    }
    if kind.is_dir() {
        fs::create_dir(to)?;
        for item in fs::read_dir(from)? {
            let item = item?;
            copy(&item.path(), &to.join(item.file_name()))?;
        }
    } else {
        fs::copy(from, to)?;
    }
    Ok(to.to_owned())
}

/// Põe a skill em `path`, no lugar do que houver. A cópia é montada ao lado e trocada
/// por renomeação, para que a ferramenta nunca veja uma skill pela metade.
pub(super) fn replace(path: &Path, skill: &Skill) -> io::Result<()> {
    let staging = staging(path)?;
    let new = staging.path().join("nova");
    write(&new, skill)?;
    if ContentHash::of_dir(&new)? != skill.hash {
        return Err(io::Error::other(
            "a cópia gravada não confere com o catálogo",
        ));
    }
    let old = staging.path().join("antiga");
    let had_old = fs::symlink_metadata(path).is_ok();
    if had_old {
        fs::rename(path, &old)?;
    }
    if let Err(error) = fs::rename(&new, path) {
        if had_old && fs::rename(&old, path).is_err() {
            // Não apaga a única cópia que restou.
            let kept = staging.keep();
            return Err(io::Error::other(format!(
                "{error}. A versão anterior está em {}",
                kept.join("antiga").display()
            )));
        }
        return Err(error);
    }
    staging.close()
}

pub(super) fn remove(path: &Path) -> io::Result<()> {
    let staging = staging(path)?;
    fs::rename(path, staging.path().join("antiga"))?;
    staging.close()
}

/// Pasta temporária no mesmo disco da skill, mas fora da pasta que as ferramentas leem.
fn staging(path: &Path) -> io::Result<TempDir> {
    let skills = path.parent().unwrap_or(path);
    fs::create_dir_all(skills)?;
    // A pasta de skills pode ser um link para outro disco.
    let real = skills.canonicalize()?;
    tempfile::Builder::new()
        .prefix(".mm-skills-")
        .tempdir_in(real.parent().unwrap_or(&real))
}

fn write(dir: &Path, skill: &Skill) -> io::Result<()> {
    fs::create_dir(dir)?;
    for (relative, file) in &skill.files {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, &file.bytes)?;
        #[cfg(unix)]
        if file.executable {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path)?.permissions().mode();
            // Execução para quem já pode ler, respeitando o umask.
            fs::set_permissions(
                &path,
                fs::Permissions::from_mode(mode | (mode & 0o444) >> 2),
            )?;
        }
    }
    Ok(())
}
