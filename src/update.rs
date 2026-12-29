//! Atualização automática do próprio app.
//!
//! O download corre em segundo plano durante o uso. A troca do executável só acontece
//! no fim, e a versão nova vale na próxima abertura. Qualquer falha é ignorada: o app
//! continua na versão atual e tenta de novo na próxima vez.

use std::io::Write;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use semver::Version;
use sha2::{Digest, Sha256};

use crate::http;

const RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
const CHECKSUMS: &str = "SHA256SUMS";
const DOWNLOAD_LIMIT: u64 = 64 * 1024 * 1024;
/// Quanto esperar, na saída, por um download que ainda não terminou.
const PATIENCE: Duration = Duration::from_secs(3);

/// Nome do executável nas releases, ou `None` se não for publicado para este sistema.
const ASSET: Option<&str> = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("mm-skills-linux-x64")
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some("mm-skills-windows-x64.exe")
} else {
    None
};

/// Só os executáveis publicados se atualizam, não os compilados por quem desenvolve.
const ENABLED: bool = option_env!("MM_SKILLS_RELEASE").is_some();

struct Download {
    version: Version,
    bytes: Vec<u8>,
}

pub struct Updater(Option<Receiver<Download>>);

impl Updater {
    /// Começa a procurar uma versão nova, sem bloquear.
    pub fn start() -> Self {
        let Some(asset) = ASSET.filter(|_| ENABLED) else {
            return Self(None);
        };
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            if let Some(download) = download_newer(asset) {
                // Sem quem receba, o app já terminou.
                let _ = sender.send(download);
            }
        });
        Self(Some(receiver))
    }

    /// Instala a versão baixada, se houver, e devolve seu número.
    pub fn finish(self) -> Option<Version> {
        let download = self.0?.recv_timeout(PATIENCE).ok()?;
        let mut file = tempfile::NamedTempFile::new().ok()?;
        file.write_all(&download.bytes).ok()?;
        // Fechado antes da troca, pois o Windows bloqueia arquivos abertos.
        let path = file.into_temp_path();
        self_replace::self_replace(&path).ok()?;
        Some(download.version)
    }
}

fn download_newer(asset: &str) -> Option<Download> {
    let version = latest_version()?;
    let current = Version::parse(env!("CARGO_PKG_VERSION")).ok()?;
    if version <= current {
        return None;
    }
    let base = format!("{RELEASES}/download/v{version}");
    let checksums = get(&format!("{base}/{CHECKSUMS}"))?;
    let expected = checksum_of(str::from_utf8(&checksums).ok()?, asset)?;
    let bytes = get(&format!("{base}/{asset}"))?;
    (hex(&Sha256::digest(&bytes)) == expected).then_some(Download { version, bytes })
}

/// Lê a versão do redirecionamento, sem usar a API do GitHub, que limita acessos.
fn latest_version() -> Option<Version> {
    let response = http::agent()
        .get(format!("{RELEASES}/latest"))
        .config()
        .max_redirects(0)
        .max_redirects_will_error(false)
        .build()
        .call()
        .ok()?;
    parse_location(response.headers().get("location")?.to_str().ok()?)
}

fn get(url: &str) -> Option<Vec<u8>> {
    let mut response = http::agent().get(url).call().ok()?;
    let body = response.body_mut().with_config().limit(DOWNLOAD_LIMIT);
    body.read_to_vec().ok()
}

fn parse_location(url: &str) -> Option<Version> {
    let (_, tag) = url.rsplit_once("/tag/v")?;
    Version::parse(tag).ok()
}

/// Procura o arquivo na saída do `sha256sum`.
fn checksum_of<'a>(checksums: &'a str, asset: &str) -> Option<&'a str> {
    checksums.lines().find_map(|line| {
        let (hash, name) = line.split_once(char::is_whitespace)?;
        (name.trim_start_matches([' ', '*']) == asset && hash.len() == 64).then_some(hash)
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_version_from_the_redirect() {
        let parse = |tag: &str| parse_location(&format!("{RELEASES}/tag/{tag}"));
        assert_eq!(parse("v1.2.3"), Some(Version::new(1, 2, 3)));
        assert_eq!(parse("outra"), None);
        // Sem nenhuma release, o GitHub redireciona para a lista.
        assert_eq!(parse_location(RELEASES), None);
    }

    #[test]
    fn finds_the_checksum_of_the_exact_file() {
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let text = format!("{a}  mm-skills-linux-x64.old\n{b}  mm-skills-linux-x64\n");
        assert_eq!(checksum_of(&text, "mm-skills-linux-x64"), Some(&*b));
        assert_eq!(checksum_of(&text, "outro"), None);
        assert_eq!(checksum_of("curto  x", "x"), None);
    }

    #[test]
    fn formats_like_sha256sum() {
        assert_eq!(
            hex(&Sha256::digest(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn development_builds_do_not_update() {
        if !ENABLED {
            assert!(Updater::start().finish().is_none());
        }
    }
}
