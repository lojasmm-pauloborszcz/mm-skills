//! Mostra o que o app enxerga nesta máquina, sem gravar nada.
//! Execute com `cargo run --example diagnostico`.

use std::env;
use std::path::Path;

use anyhow::Context;
use mm_skills::agents::{self, Destination, Scope};
use mm_skills::catalog::Source;
use mm_skills::hash::ContentHash;
use mm_skills::paths::Paths;

fn main() -> anyhow::Result<()> {
    let paths = Paths::from_system().context("a home do usuário não foi encontrada")?;
    let tools = agents::detect(&paths.home, env::var_os("PATH").as_deref());

    println!("Destinos globais");
    for destination in Destination::ALL {
        let Some(dir) = destination.skills_dir(&paths.home, &Scope::Global) else {
            continue;
        };
        let names: Vec<_> = tools
            .iter()
            .filter(|tool| tool.destination() == destination)
            .map(ToString::to_string)
            .collect();
        let names = if names.is_empty() {
            "nenhuma ferramenta detectada".into()
        } else {
            names.join(", ")
        };
        println!("  {destination}: {} ({names})", dir.display());
    }
    if cfg!(not(windows)) {
        for tool in agents::detect_windows_side(Path::new("/mnt/c/Users")) {
            println!("  No Windows, fora do alcance daqui: {tool}");
        }
    }

    let source = Source::from_config(&paths.config_file)?;
    let catalog = source.fetch()?;
    println!("\nCatálogo {source}, commit {:.7}", catalog.commit);
    for (name, skill) in &catalog.skills {
        println!("  {name} ({} arquivos)", skill.files.len());
        for destination in Destination::ALL {
            let Some(dir) = destination.skills_dir(&paths.home, &Scope::Global) else {
                continue;
            };
            let installed = dir.join(name.as_str());
            if installed.is_dir() {
                let same = ContentHash::of_dir(&installed)? == skill.hash;
                let status = if same { "idêntica" } else { "diferente" };
                println!("    {destination}: {status}");
            }
        }
    }
    for problem in &catalog.problems {
        println!("  Ignorada: {}: {}", problem.folder, problem.reason);
    }
    Ok(())
}
