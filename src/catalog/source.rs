//! Repositório de origem do catálogo e seu download.

use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;
use std::{fmt, fs, io};

use serde::Deserialize;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig};

use super::{ArchiveError, Catalog};

const DOWNLOAD_LIMIT: u64 = 16 * 1024 * 1024;

/// Repositório do GitHub, no formato `dono/repo`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Source {
    owner: String,
    repo: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("repositório inválido: {0:?}. Use o formato dono/repo")]
pub struct InvalidSource(String);

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("não foi possível ler {}", path.display())]
    Io { path: PathBuf, source: io::Error },
    #[error("configuração inválida em {}: {source}", path.display())]
    Invalid {
        path: PathBuf,
        source: toml::de::Error,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("catálogo não encontrado: {0}")]
    NotFound(Source),
    #[error("não foi possível baixar o catálogo: {0}")]
    Http(#[from] ureq::Error),
    #[error(transparent)]
    Archive(#[from] ArchiveError),
}

impl Default for Source {
    fn default() -> Self {
        Self {
            owner: "lojasmm-pauloborszcz".into(),
            repo: "ade".into(),
        }
    }
}

impl TryFrom<String> for Source {
    type Error = InvalidSource;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let valid = |part: &str| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        };
        match text.split_once('/') {
            Some((owner, repo)) if valid(owner) && valid(repo) => Ok(Self {
                owner: owner.into(),
                repo: repo.into(),
            }),
            _ => Err(InvalidSource(text)),
        }
    }
}

impl FromStr for Source {
    type Err = InvalidSource;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.to_owned().try_into()
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.owner, self.repo)
    }
}

impl Source {
    /// Lê a chave `catalogo` do arquivo de configuração. Sem arquivo ou sem a chave,
    /// usa o catálogo padrão.
    pub fn from_config(path: &Path) -> Result<Self, ConfigError> {
        #[derive(Deserialize)]
        struct Config {
            #[serde(rename = "catalogo", default)]
            catalog: Source,
        }
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => {
                return Err(ConfigError::Io {
                    path: path.into(),
                    source,
                });
            }
        };
        toml::from_str::<Config>(&text)
            .map(|config| config.catalog)
            .map_err(|source| ConfigError::Invalid {
                path: path.into(),
                source,
            })
    }

    /// Baixa e lê o branch `main`. Não usa a API do GitHub, que limita acessos sem login.
    pub fn fetch(&self) -> Result<Catalog, DownloadError> {
        let url = format!("https://codeload.github.com/{self}/tar.gz/refs/heads/main");
        let agent: Agent = Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .https_only(true)
            .user_agent(concat!("mm-skills/", env!("CARGO_PKG_VERSION")))
            .tls_config(
                TlsConfig::builder()
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .into();
        let mut response = agent.get(&url).call().map_err(|e| match e {
            ureq::Error::StatusCode(404) => DownloadError::NotFound(self.clone()),
            e => DownloadError::Http(e),
        })?;
        let bytes = response
            .body_mut()
            .with_config()
            .limit(DOWNLOAD_LIMIT)
            .read_to_vec()?;
        Ok(Catalog::from_tar_gz(bytes.as_slice())?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_owner_and_repo() {
        let source: Source = "acme/minhas_skills.v2".parse().unwrap();
        assert_eq!(source.to_string(), "acme/minhas_skills.v2");
        for text in ["", "acme", "acme/", "/x", "a/b/c", "a/..", "a/b?x", "a b/c"] {
            assert!(text.parse::<Source>().is_err(), "{text}");
        }
    }

    #[test]
    fn reads_the_config_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        assert_eq!(Source::from_config(&path).unwrap(), Source::default());
        fs::write(&path, "").unwrap();
        assert_eq!(Source::from_config(&path).unwrap(), Source::default());
        fs::write(&path, "catalogo = \"acme/skills\"").unwrap();
        assert_eq!(
            Source::from_config(&path).unwrap().to_string(),
            "acme/skills"
        );
        fs::write(&path, "catalogo = \"acme\"").unwrap();
        assert!(Source::from_config(&path).is_err());
    }
}
