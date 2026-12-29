//! Leitura do `.tar.gz` que o GitHub gera para um branch.

use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::{Component, Path};

use flate2::read::GzDecoder;
use tar::{Archive, EntryType};

use super::{Catalog, Manifest, Problem, Skill, SkillFile, SkillName};
use crate::hash::{ContentHash, MANIFEST};

const FILE_LIMIT: u64 = 1024 * 1024;
const TOTAL_LIMIT: u64 = 64 * 1024 * 1024;

/// Problemas que invalidam o catálogo inteiro.
#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("o catálogo baixado está corrompido: {0}")]
    Io(#[from] io::Error),
    #[error("o catálogo passa do tamanho máximo")]
    TooLarge,
    #[error("o catálogo contém um caminho não permitido: {0:?}")]
    UnsafePath(String),
    #[error("o catálogo contém um arquivo de tipo não permitido: {0:?}")]
    UnsupportedEntry(String),
    #[error("o catálogo não informa o commit de origem")]
    MissingCommit,
}

type Files = BTreeMap<String, SkillFile>;

impl Catalog {
    /// Lê as skills de `skills/<nome>/`. O restante do repositório é ignorado.
    pub fn from_tar_gz(compressed: impl Read) -> Result<Self, ArchiveError> {
        Self::from_tar(GzDecoder::new(compressed), TOTAL_LIMIT)
    }

    fn from_tar(tar: impl Read, limit: u64) -> Result<Self, ArchiveError> {
        // Limita os bytes já descompactados. A folga de um byte distingue
        // um arquivo no tamanho exato de um que passou do limite.
        let mut archive = Archive::new(tar.take(limit + 1));
        let result = read_entries(&mut archive);
        if archive.into_inner().limit() == 0 {
            return Err(ArchiveError::TooLarge);
        }
        let (commit, folders) = result?;

        let mut catalog = Self {
            commit: commit.ok_or(ArchiveError::MissingCommit)?,
            skills: BTreeMap::new(),
            problems: Vec::new(),
        };
        for (folder, files) in folders {
            match parse_skill(&folder, files) {
                Ok((name, skill)) => {
                    catalog.skills.insert(name, skill);
                }
                Err(reason) => catalog.problems.push(Problem { folder, reason }),
            }
        }
        Ok(catalog)
    }
}

fn read_entries(
    archive: &mut Archive<impl Read>,
) -> Result<(Option<String>, BTreeMap<String, Files>), ArchiveError> {
    let mut commit = None;
    let mut folders: BTreeMap<String, Files> = BTreeMap::new();
    for entry in archive.entries()? {
        let mut entry = entry?;
        let kind = entry.header().entry_type();
        if kind == EntryType::XGlobalHeader {
            let mut header = String::new();
            entry
                .by_ref()
                .take(FILE_LIMIT)
                .read_to_string(&mut header)?;
            commit = parse_commit(&header).or(commit);
            continue;
        }
        let parts = safe_parts(&entry.path()?)?;
        // <repo>-main/skills/<nome>/<arquivo>
        let [_, root, folder, file @ ..] = parts.as_slice() else {
            continue;
        };
        if root != "skills" || kind == EntryType::Directory {
            continue;
        }
        let shown = parts.join("/");
        if kind != EntryType::Regular {
            return Err(ArchiveError::UnsupportedEntry(shown));
        }
        if file.is_empty() {
            continue; // arquivo solto em skills/
        }
        if entry.size() > FILE_LIMIT {
            return Err(ArchiveError::TooLarge);
        }
        let executable = entry.header().mode()? & 0o111 != 0;
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        folders
            .entry(folder.clone())
            .or_default()
            .insert(file.join("/"), SkillFile { bytes, executable });
    }
    Ok((commit, folders))
}

/// Divide o caminho em partes que sejam nomes simples também no Windows.
fn safe_parts(path: &Path) -> Result<Vec<String>, ArchiveError> {
    path.components()
        .map(|component| match component {
            Component::Normal(part) => part.to_str().filter(|p| is_safe_name(p)),
            _ => None,
        })
        .map(|part| part.map(str::to_owned))
        .collect::<Option<_>>()
        .ok_or_else(|| ArchiveError::UnsafePath(path.display().to_string()))
}

fn is_safe_name(part: &str) -> bool {
    !part.contains(|c: char| c.is_control() || r#"\/:*?"<>|"#.contains(c))
        && !part.ends_with(['.', ' '])
}

/// O `git archive` grava o commit como comentário no cabeçalho global.
fn parse_commit(header: &str) -> Option<String> {
    header
        .lines()
        .find_map(|line| line.split_once(" comment=").map(|(_, commit)| commit))
        .filter(|c| matches!(c.len(), 40 | 64) && c.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_owned)
}

fn parse_skill(folder: &str, mut files: Files) -> Result<(SkillName, Skill), String> {
    let name: SkillName = folder.parse().map_err(|e| format!("{e}"))?;
    let manifest = match files.remove(MANIFEST) {
        Some(file) => Manifest::parse(text(&file, MANIFEST)?).map_err(|e| e.to_string())?,
        None => Manifest::default(),
    };
    let main = files.get("SKILL.md").ok_or("SKILL.md ausente")?;
    let main = text(main, "SKILL.md")?;
    if front_matter(main, "name") != Some(folder) {
        return Err("o name do SKILL.md difere do nome da pasta".into());
    }
    let description = front_matter(main, "description")
        .ok_or("SKILL.md sem description")?
        .to_owned();
    let hash = ContentHash::of_files(files.iter().map(|(p, f)| (p.as_str(), f.bytes.as_slice())));
    let skill = Skill {
        description,
        manifest,
        hash,
        files,
    };
    Ok((name, skill))
}

fn text<'a>(file: &'a SkillFile, name: &str) -> Result<&'a str, String> {
    str::from_utf8(&file.bytes).map_err(|_| format!("{name} não está em UTF-8"))
}

/// Campo de uma linha do cabeçalho. O validador do catálogo garante esse formato.
fn front_matter<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut lines = text.lines();
    if lines.next()? != "---" {
        return None;
    }
    let value = lines
        .take_while(|line| *line != "---")
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))?
        .trim();
    let unquoted = ['"', '\'']
        .into_iter()
        .find_map(|q| value.strip_prefix(q)?.strip_suffix(q))
        .unwrap_or(value);
    (!unquoted.is_empty()).then_some(unquoted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tar::{Builder, Header};

    const COMMIT: &str = "d099a2751b84859db5ccf49381df08999ff2ebf9";

    struct Tar(Builder<Vec<u8>>);

    impl Tar {
        fn new() -> Self {
            let mut tar = Self(Builder::new(Vec::new()));
            let comment = format!("52 comment={COMMIT}\n");
            tar.entry(
                "pax_global_header",
                EntryType::XGlobalHeader,
                0o644,
                &comment,
            );
            tar
        }

        /// Grava o nome direto no cabeçalho, pois `Builder` recusa caminhos inseguros.
        fn entry(&mut self, path: &str, kind: EntryType, mode: u32, content: &str) {
            let mut header = Header::new_ustar();
            header.as_old_mut().name[..path.len()].copy_from_slice(path.as_bytes());
            header.set_entry_type(kind);
            header.set_mode(mode);
            header.set_size(content.len() as u64);
            header.set_cksum();
            self.0.append(&header, content.as_bytes()).unwrap();
        }

        fn file(mut self, path: &str, content: &str) -> Self {
            self.entry(path, EntryType::Regular, 0o644, content);
            self
        }

        fn skill(self, name: &str) -> Self {
            let text = format!("---\nname: {name}\ndescription: Faz algo.\n---\n");
            self.file(&format!("ade-main/skills/{name}/SKILL.md"), &text)
        }

        fn read(self) -> Result<Catalog, ArchiveError> {
            self.read_with_limit(TOTAL_LIMIT)
        }

        fn read_with_limit(self, limit: u64) -> Result<Catalog, ArchiveError> {
            Catalog::from_tar(self.0.into_inner().unwrap().as_slice(), limit)
        }
    }

    #[test]
    fn reads_skills_and_ignores_the_rest() {
        let mut tar = Tar::new()
            .file("ade-main/README.md", "oi")
            .file("ade-main/skills/LEIAME.md", "oi")
            .skill("base")
            .file("ade-main/skills/base/skill.toml", "schema = 1");
        tar.entry(
            "ade-main/skills/base/scripts/a.sh",
            EntryType::Regular,
            0o755,
            "echo",
        );
        let catalog = tar.read().unwrap();
        assert_eq!(catalog.commit, COMMIT);
        assert_eq!(catalog.problems, []);
        assert_eq!(catalog.skills.len(), 1);
        let skill = &catalog.skills[&"base".parse().unwrap()];
        assert_eq!(skill.description, "Faz algo.");
        let files: Vec<_> = skill
            .files
            .iter()
            .map(|(p, f)| (p.as_str(), f.executable))
            .collect();
        assert_eq!(files, [("SKILL.md", false), ("scripts/a.sh", true)]);
    }

    #[test]
    fn a_broken_skill_does_not_hide_the_others() {
        let catalog = Tar::new()
            .skill("boa")
            .file("ade-main/skills/Ruim/SKILL.md", "x")
            .file("ade-main/skills/sem-principal/a.md", "x")
            .file(
                "ade-main/skills/trocada/SKILL.md",
                "---\nname: outra\ndescription: x\n---\n",
            )
            .skill("futura")
            .file("ade-main/skills/futura/skill.toml", "schema = 9")
            .read()
            .unwrap();
        assert_eq!(catalog.skills.len(), 1);
        let folders: Vec<_> = catalog.problems.iter().map(|p| p.folder.as_str()).collect();
        assert_eq!(folders, ["Ruim", "futura", "sem-principal", "trocada"]);
    }

    #[test]
    fn rejects_unsafe_paths() {
        for path in [
            "ade-main/skills/base/../../../x",
            "/etc/x",
            r"ade-main/skills/base/..\..\x",
            "ade-main/skills/base/C:x",
            "ade-main/skills/base/x.",
        ] {
            let result = Tar::new().file(path, "x").read();
            assert!(
                matches!(result, Err(ArchiveError::UnsafePath(_))),
                "{path}: {result:?}"
            );
        }
    }

    #[test]
    fn rejects_links() {
        for kind in [EntryType::Symlink, EntryType::Link] {
            let mut tar = Tar::new().skill("base");
            tar.entry("ade-main/skills/base/x", kind, 0o777, "");
            assert!(matches!(tar.read(), Err(ArchiveError::UnsupportedEntry(_))));
        }
    }

    #[test]
    fn enforces_size_limits() {
        let big = "x".repeat(FILE_LIMIT as usize + 1);
        let tar = Tar::new().file("ade-main/skills/base/x", &big);
        assert!(matches!(tar.read(), Err(ArchiveError::TooLarge)));

        let size = Tar::new().skill("base").0.into_inner().unwrap().len() as u64;
        let read = |limit| Tar::new().skill("base").read_with_limit(limit);
        assert!(read(size).is_ok());
        assert!(matches!(read(size / 2), Err(ArchiveError::TooLarge)));
    }

    #[test]
    fn requires_the_commit() {
        let tar = Tar(Builder::new(Vec::new())).skill("base");
        assert!(matches!(tar.read(), Err(ArchiveError::MissingCommit)));
    }

    #[test]
    fn corrupted_download_is_an_error() {
        assert!(matches!(
            Catalog::from_tar_gz(b"<html>".as_slice()),
            Err(ArchiveError::Io(_))
        ));
    }

    #[test]
    fn reads_quoted_fields() {
        let text = "---\nname: 'a'\ndescription: \"b: c\"\nvazio:\n---\nfora: x\n";
        assert_eq!(front_matter(text, "name"), Some("a"));
        assert_eq!(front_matter(text, "description"), Some("b: c"));
        assert_eq!(front_matter(text, "vazio"), None);
        assert_eq!(front_matter(text, "fora"), None);
    }
}
