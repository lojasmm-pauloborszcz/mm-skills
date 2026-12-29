//! Usa a rede. Execute com `cargo test -- --ignored`.

use mm_skills::catalog::{DownloadError, Source};

#[test]
#[ignore = "usa a rede"]
fn published_catalog_is_readable() {
    let catalog = Source::default().fetch().unwrap();
    assert_eq!(catalog.problems, []);
    let setup = &catalog.skills[&"setup-lojasmm".parse().unwrap()];
    assert!(setup.files["scripts/ubuntu.sh"].executable);
    for skill in catalog.skills.values() {
        for dependency in &skill.manifest.dependencies {
            assert!(catalog.skills.contains_key(dependency));
        }
    }
}

#[test]
#[ignore = "usa a rede"]
fn missing_repository_is_reported() {
    let source: Source = "lojasmm-pauloborszcz/repo-que-nao-existe".parse().unwrap();
    assert!(matches!(source.fetch(), Err(DownloadError::NotFound(_))));
}
