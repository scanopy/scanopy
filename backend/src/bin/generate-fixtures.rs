//! Generates metadata fixture JSON files for the frontend.
//!
//! Run with: cargo run --bin generate-fixtures [-- --force | --verify-logos]
//! Or via: make generate-fixtures [FORCE=1]
//!
//! The logo catalog, `ui/static/logos/catalog/`, is committed. By default the generator downloads
//! new logos and ones whose URL changed into it, for a developer to commit. `--force` downloads
//! every logo again. `--verify-logos` downloads nothing and fails when the catalog doesn't match
//! the logos in the code; CI and the Docker build pass it. Without `--output-dir` (a checkout,
//! not the Docker build) it also refreshes the README's generated spans.

use scanopy::server::shared::fixtures::{LogoSync, generate_ui_data_fixtures, update_readme};
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let output_dir = parse_output_dir(&args);
    let logo_sync = if args.iter().any(|a| a == "--verify-logos") {
        LogoSync::Verify
    } else if args.iter().any(|a| a == "--force") {
        LogoSync::Redownload
    } else {
        LogoSync::Update
    };
    generate_ui_data_fixtures(
        output_dir
            .as_deref()
            .unwrap_or(std::path::Path::new("../ui/src/lib/data")),
        logo_sync,
    );
    if output_dir.is_none() {
        update_readme();
    }
}

fn parse_output_dir(args: &[String]) -> Option<PathBuf> {
    for i in 1..args.len() {
        if args[i] == "--output-dir" {
            if let Some(dir) = args.get(i + 1) {
                return Some(PathBuf::from(dir));
            }
            eprintln!("Error: --output-dir requires a path argument");
            std::process::exit(1);
        }
    }
    None
}
