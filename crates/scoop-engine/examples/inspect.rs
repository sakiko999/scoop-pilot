//! Read-only catalog smoke test for a real Scoop root, on any host.
use scoop_engine::{Environment, Scanner};

fn main() {
    let root = std::env::args_os().nth(1).expect("pass a Scoop root");
    let mut scanner = Scanner::default();
    for _ in 0..2 {
        let catalog = scanner.scan(Environment::at(std::path::Path::new(&root)));
        println!(
            "{} packages, {} buckets, {} cached files, {} warnings in {} ms",
            catalog.packages.len(),
            catalog.buckets.len(),
            catalog.cache.len(),
            catalog.warnings.len(),
            catalog.elapsed_ms
        );
        for item in catalog.warnings.iter().take(8) {
            eprintln!("{item}");
        }
    }
}
