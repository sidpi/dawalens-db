mod builder;
mod classifier;
mod merger;
mod normalizer;

use std::collections::BTreeMap;
use std::path::PathBuf;

use clap::Parser;

use crate::builder::{build_database, read_generics, verify_brands};
use crate::merger::{merge, read_source, Source, SourceRow};

pub const REQUIRED_BRANDS: &[&str] = &[
    "Sumo",
    "Dolo 650",
    "Telma 40",
    "Telma-H",
    "Pan 40",
    "Pan-D",
    "Glycomet 500 SR",
];

#[derive(Debug, Parser)]
#[command(name = "dawalens-db", about = "Build the compact DawaLens medicines database")]
struct Args {
    #[arg(long)]
    all_india: Vec<PathBuf>,
    #[arg(long)]
    apollo: Vec<PathBuf>,
    #[arg(long)]
    onemg: Vec<PathBuf>,
    #[arg(long)]
    hf: Vec<PathBuf>,
    #[arg(long, default_value = "data/janaushadhi.csv")]
    janaushadhi: PathBuf,
    #[arg(long, default_value = "data/custom_overrides.csv")]
    overrides: PathBuf,
    #[arg(long, default_value = "dist")]
    out_dir: PathBuf,
    #[arg(long, default_value = "dev")]
    version: String,
    #[arg(long, default_value = "dawalens/dawalens-db")]
    repo: String,
    #[arg(long)]
    verify: bool,
}

fn collect(paths: &[PathBuf], source: Source, counts: &mut BTreeMap<String, usize>) -> Result<Vec<SourceRow>, String> {
    let mut rows = Vec::new();
    for path in paths {
        let found = read_source(path, source)?;
        counts
            .entry(source.name().to_string())
            .and_modify(|count| *count += found.len())
            .or_insert(found.len());
        rows.extend(found);
    }
    if paths.is_empty() {
        counts.entry(source.name().to_string()).or_insert(0);
    }
    Ok(rows)
}

fn run(args: Args) -> Result<(), String> {
    let mut counts = BTreeMap::new();
    let mut rows = Vec::new();
    rows.extend(collect(&args.all_india, Source::AllIndia, &mut counts)?);
    rows.extend(collect(&args.apollo, Source::Apollo, &mut counts)?);
    rows.extend(collect(&args.onemg, Source::OneMg, &mut counts)?);
    rows.extend(collect(&args.hf, Source::Hf, &mut counts)?);
    rows.extend(collect(&[args.overrides.clone()], Source::Override, &mut counts)?);

    let (brands, conflicts) = merge(rows);
    let generics = read_generics(&args.janaushadhi)?;
    let consensus = brands.iter().filter(|brand| brand.source_count >= 2).count();

    let report = build_database(
        &brands,
        &generics,
        &conflicts,
        &counts,
        &args.out_dir,
        &args.version,
        &args.repo,
    )?;

    println!("source rows: {:?}", counts);
    println!("merged unique brands: {}", report.brand_count);
    println!("multi-source consensus brands: {}", consensus);
    println!("aliases: {}", report.alias_count);
    println!("generics: {}", report.generic_count);
    println!("uncompressed size MB: {:.2}", report.db_bytes as f64 / 1_048_576.0);
    println!("compressed size MB: {:.2}", report.zst_bytes as f64 / 1_048_576.0);
    println!("sha256_db: {}", report.sha256_db);
    println!("sha256_zst: {}", report.sha256_zst);

    if args.verify {
        let results = verify_brands(&args.out_dir.join("medicines.db"), REQUIRED_BRANDS)?;
        for result in &results {
            println!(
                "verify {}: found={} {:.3}ms",
                result.brand, result.found, result.elapsed_ms
            );
        }
        let missing: Vec<&str> = results
            .iter()
            .filter(|result| !result.found || result.elapsed_ms >= 15.0)
            .map(|result| result.brand.as_str())
            .collect();
        if !missing.is_empty() {
            return Err(format!("verification failed for: {}", missing.join(", ")));
        }
    }
    Ok(())
}

fn main() {
    if let Err(error) = run(Args::parse()) {
        eprintln!("dawalens-db: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn pipeline_builds_and_verifies_required_strips() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let out = tempfile::tempdir().unwrap();
        let mut counts = BTreeMap::new();
        let override_rows = collect(
            &[root.join("data/custom_overrides.csv")],
            Source::Override,
            &mut counts,
        )
        .unwrap();
        let (brands, conflicts) = merge(override_rows);
        let generics = read_generics(&root.join("data/janaushadhi.csv")).unwrap();
        let report = build_database(
            &brands,
            &generics,
            &conflicts,
            &counts,
            out.path(),
            "test",
            "dawalens/dawalens-db",
        )
        .unwrap();
        assert_eq!(report.brand_count, 17);
        let results = verify_brands(&out.path().join("medicines.db"), REQUIRED_BRANDS).unwrap();
        for result in results {
            assert!(result.found, "{} should resolve", result.brand);
            assert!(result.elapsed_ms < 15.0, "{} took too long", result.brand);
        }
    }
}
