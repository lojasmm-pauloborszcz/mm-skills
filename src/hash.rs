//! Hash do conteúdo de uma skill, igual em todos os sistemas.
//!
//! Entram o caminho relativo e o conteúdo de cada arquivo. Ficam de fora as permissões,
//! que não existem no Windows, e os arquivos que não fazem parte da skill instalada.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::{fs, io};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Metadados do catálogo, que não são instalados.
pub const MANIFEST: &str = "skill.toml";

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ContentHash(String);

impl ContentHash {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Hash de arquivos em memória, com caminhos relativos separados por `/`.
    pub fn of_files<'a>(files: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> Self {
        let entries = files
            .into_iter()
            .filter(|(path, _)| !is_ignored(path))
            .map(|(path, bytes)| (path.to_owned(), Entry::file(bytes)))
            .collect();
        Self::of_entries(&entries)
    }

    /// Hash de uma pasta instalada. Links simbólicos não são seguidos: entram no hash
    /// como links, para que a skill apareça como editada.
    pub fn of_dir(dir: &Path) -> io::Result<Self> {
        let mut entries = BTreeMap::new();
        collect(dir, "", &mut entries)?;
        Ok(Self::of_entries(&entries))
    }

    fn of_entries(entries: &BTreeMap<String, Entry>) -> Self {
        let mut hasher = Sha256::new();
        for (path, entry) in entries {
            hasher.update([entry.kind]);
            hasher.update((path.len() as u64).to_le_bytes());
            hasher.update(path);
            hasher.update(entry.digest);
        }
        let mut hex = String::with_capacity(64);
        for byte in hasher.finalize() {
            // Escrever em uma String nunca falha.
            let _ = write!(hex, "{byte:02x}");
        }
        Self(hex)
    }
}

struct Entry {
    kind: u8,
    digest: [u8; 32],
}

impl Entry {
    fn file(bytes: &[u8]) -> Self {
        Self {
            kind: b'f',
            digest: Sha256::digest(bytes).into(),
        }
    }

    fn link(target: &Path) -> Self {
        Self {
            kind: b'l',
            digest: Sha256::digest(target.to_string_lossy().as_bytes()).into(),
        }
    }
}

fn collect(dir: &Path, prefix: &str, entries: &mut BTreeMap<String, Entry>) -> io::Result<()> {
    for item in fs::read_dir(dir)? {
        let item = item?;
        let path = format!("{prefix}{}", item.file_name().to_string_lossy());
        if is_ignored(&path) {
            continue;
        }
        let kind = item.file_type()?;
        if kind.is_symlink() {
            entries.insert(path, Entry::link(&fs::read_link(item.path())?));
        } else if kind.is_dir() {
            collect(&item.path(), &format!("{path}/"), entries)?;
        } else {
            entries.insert(path, Entry::file(&fs::read(item.path())?));
        }
    }
    Ok(())
}

fn is_ignored(path: &str) -> bool {
    path == MANIFEST || path.ends_with(".pyc") || path.split('/').any(|p| p == "__pycache__")
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [(&str, &[u8]); 2] = [("SKILL.md", b"oi"), ("scripts/a.py", b"print()")];

    fn write(dir: &Path, path: &str, bytes: &[u8]) {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, bytes).unwrap();
    }

    fn installed() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, bytes) in FILES {
            write(dir.path(), path, bytes);
        }
        dir
    }

    #[test]
    fn folder_and_memory_agree_in_any_order() {
        let dir = installed();
        let hash = ContentHash::of_dir(dir.path()).unwrap();
        assert_eq!(hash, ContentHash::of_files(FILES));
        assert_eq!(hash, ContentHash::of_files(FILES.into_iter().rev()));
        assert_eq!(hash.as_str().len(), 64);
    }

    #[test]
    fn format_is_stable() {
        // Mudar este valor faz todas as skills instaladas parecerem editadas.
        assert_eq!(
            ContentHash::of_files(FILES).as_str(),
            "d0a88c559cb1cf2f492610b43ad2a454f7ddadc708ce37677b7ffb5ffb79d5da"
        );
    }

    #[test]
    fn ignores_manifest_and_python_cache() {
        let dir = installed();
        write(dir.path(), "skill.toml", b"schema = 1");
        write(dir.path(), "scripts/__pycache__/a.pyc", b"x");
        assert_eq!(
            ContentHash::of_dir(dir.path()).unwrap(),
            ContentHash::of_files(FILES)
        );
        write(dir.path(), "assets/skill.toml", b"faz parte da skill");
        assert_ne!(
            ContentHash::of_dir(dir.path()).unwrap(),
            ContentHash::of_files(FILES)
        );
    }

    #[test]
    fn notices_changed_renamed_and_added_files() {
        let original = ContentHash::of_files(FILES);
        for (path, bytes) in [("SKILL.md", b"tchau"), ("novo.md", b"extra")] {
            let dir = installed();
            write(dir.path(), path, bytes);
            assert_ne!(ContentHash::of_dir(dir.path()).unwrap(), original);
        }
        let dir = installed();
        fs::rename(dir.path().join("SKILL.md"), dir.path().join("X.md")).unwrap();
        assert_ne!(ContentHash::of_dir(dir.path()).unwrap(), original);
    }

    #[cfg(unix)]
    #[test]
    fn link_differs_from_file_with_same_content() {
        let dir = installed();
        let file = dir.path().join("SKILL.md");
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink("scripts/a.py", &file).unwrap();
        assert_ne!(
            ContentHash::of_dir(dir.path()).unwrap(),
            ContentHash::of_files(FILES)
        );
    }
}
