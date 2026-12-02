//! SQLite + FTS5 database builder, Zstd compression, manifest and verification.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::merger::{Conflict, MergedBrand};
use crate::normalizer::{brand_core_alias, brand_name_norm, canonical_salt, release_type};

#[derive(Debug, Clone, Deserialize)]
pub struct GenericRow {
    pub drug_code: String,
    pub generic_name: String,
    pub canonical_composition: String,
    #[serde(default)]
    pub release_type: String,
    pub dosage_form: String,
    pub unit_size: String,
    pub mrp_inr: f64,
}

pub fn read_generics(path: &Path) -> Result<Vec<GenericRow>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    csv::Reader::from_path(path)
        .map_err(|error| error.to_string())?
        .deserialize::<GenericRow>()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

#[derive(Debug, Clone, Serialize)]
struct Manifest {
    schema_version: u32,
    version: String,
    repo: String,
    download_url: String,
    sha256_zst: String,
    sha256_db: String,
    compressed_bytes: u64,
    uncompressed_bytes: u64,
    brand_count: usize,
    alias_count: usize,
    generic_count: usize,
    built_at: String,
}

#[derive(Debug, Clone)]
pub struct BuildReport {
    pub brand_count: usize,
    pub alias_count: usize,
    pub generic_count: usize,
    pub db_bytes: u64,
    pub zst_bytes: u64,
    pub sha256_db: String,
    pub sha256_zst: String,
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn compress_zstd(data: &[u8], level: i32) -> Result<Vec<u8>, String> {
    zstd::stream::encode_all(data, level).map_err(|error| error.to_string())
}

#[cfg(test)]
pub fn decompress_zstd(data: &[u8]) -> Result<Vec<u8>, String> {
    zstd::stream::decode_all(data).map_err(|error| error.to_string())
}

fn write_conflicts(path: &Path, conflicts: &[Conflict]) -> Result<(), String> {
    let mut text = String::from("# Cross-source conflicts\n\n");
    if conflicts.is_empty() {
        text.push_str("No conflicting salt keys found for the same brand name.\n");
    } else {
        text.push_str("| brand_name_norm | distinct salt keys | sources |\n|---|---|---|\n");
        for conflict in conflicts.iter().take(50) {
            text.push_str(&format!(
                "| {} | {} | {} |\n",
                conflict.brand_name_norm,
                conflict.salt_keys.join(", "),
                conflict.sources.join(", ")
            ));
        }
    }
    fs::write(path, text).map_err(|error| error.to_string())
}

pub fn build_database(
    brands: &[MergedBrand],
    generics: &[GenericRow],
    conflicts: &[Conflict],
    source_counts: &BTreeMap<String, usize>,
    out_dir: &Path,
    version: &str,
    repo: &str,
) -> Result<BuildReport, String> {
    fs::create_dir_all(out_dir).map_err(|error| error.to_string())?;
    let db_path = out_dir.join("medicines.db");
    let zst_path = out_dir.join("medicines.db.zst");
    if db_path.exists() {
        fs::remove_file(&db_path).map_err(|error| error.to_string())?;
    }

    let mut conn = Connection::open(&db_path).map_err(|error| error.to_string())?;
    conn.execute_batch(
        "CREATE TABLE brands (
            id INTEGER PRIMARY KEY,
            brand_name TEXT NOT NULL,
            brand_name_norm TEXT NOT NULL,
            brand_core_alias TEXT NOT NULL,
            manufacturer TEXT,
            price_inr REAL,
            pack_size TEXT,
            canonical_salt_key TEXT NOT NULL,
            raw_composition TEXT NOT NULL,
            release_type TEXT NOT NULL,
            dosage_form TEXT,
            drug_category TEXT,
            therapeutic_class TEXT,
            plain_category TEXT NOT NULL,
            common_use_en TEXT NOT NULL,
            safety_caution TEXT,
            source_count INTEGER NOT NULL DEFAULT 1,
            sources_mask TEXT
         );
         CREATE TABLE brand_aliases (
            alias_norm TEXT NOT NULL,
            brand_id INTEGER NOT NULL REFERENCES brands(id)
         );
         CREATE VIRTUAL TABLE brands_fts USING fts5(
            brand_name_norm,
            brand_core_alias,
            canonical_salt_key,
            content='brands',
            content_rowid='id',
            tokenize='unicode61 remove_diacritics 2'
         );
         CREATE TABLE janaushadhi_generics (
            drug_code TEXT PRIMARY KEY,
            generic_name TEXT,
            canonical_salt_key TEXT NOT NULL,
            release_type TEXT NOT NULL,
            dosage_form TEXT,
            unit_size TEXT,
            mrp_inr REAL
         );",
    )
    .map_err(|error| error.to_string())?;

    let mut alias_count = 0;
    {
        let tx = conn.transaction().map_err(|error| error.to_string())?;
        {
            let mut insert_brand = tx
                .prepare(
                    "INSERT INTO brands (id, brand_name, brand_name_norm, brand_core_alias,
                     manufacturer, price_inr, pack_size, canonical_salt_key, raw_composition,
                     release_type, dosage_form, drug_category, therapeutic_class, plain_category,
                     common_use_en, safety_caution, source_count, sources_mask)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
                )
                .map_err(|error| error.to_string())?;
            let mut insert_alias = tx
                .prepare("INSERT INTO brand_aliases (alias_norm, brand_id) VALUES (?1, ?2)")
                .map_err(|error| error.to_string())?;
            for (index, brand) in brands.iter().enumerate() {
                let id = index as i64 + 1;
                insert_brand
                    .execute(params![
                        id,
                        brand.brand_name,
                        brand.brand_name_norm,
                        brand.brand_core_alias,
                        brand.manufacturer,
                        brand.price_inr,
                        brand.pack_size,
                        brand.canonical_salt_key,
                        brand.raw_composition,
                        brand.release_type,
                        brand.dosage_form,
                        brand.therapeutic_class,
                        brand.therapeutic_class,
                        brand.plain_category,
                        brand.common_use_en,
                        brand.safety_caution,
                        brand.source_count,
                        brand.sources_mask
                    ])
                    .map_err(|error| error.to_string())?;
                for alias in &brand.aliases {
                    if alias.is_empty() {
                        continue;
                    }
                    insert_alias
                        .execute(params![alias, id])
                        .map_err(|error| error.to_string())?;
                    alias_count += 1;
                }
            }
        }
        {
            let mut insert_generic = tx
                .prepare(
                    "INSERT INTO janaushadhi_generics (drug_code, generic_name,
                     canonical_salt_key, release_type, dosage_form, unit_size, mrp_inr)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                )
                .map_err(|error| error.to_string())?;
            for generic in generics {
                insert_generic
                    .execute(params![
                        generic.drug_code,
                        generic.generic_name,
                        canonical_salt(&generic.canonical_composition),
                        release_type(&format!(
                            "{} {}",
                            generic.release_type, generic.canonical_composition
                        )),
                        generic.dosage_form,
                        generic.unit_size,
                        generic.mrp_inr
                    ])
                    .map_err(|error| error.to_string())?;
            }
        }
        tx.execute("INSERT INTO brands_fts (brands_fts) VALUES ('rebuild')", [])
            .map_err(|error| error.to_string())?;
        tx.commit().map_err(|error| error.to_string())?;
    }

    conn.execute_batch(
        "CREATE INDEX idx_brand_aliases_norm ON brand_aliases(alias_norm);
         CREATE INDEX idx_brands_name_norm ON brands(brand_name_norm);
         CREATE INDEX idx_brands_core_alias ON brands(brand_core_alias);
         CREATE INDEX idx_brands_salt_release ON brands(canonical_salt_key, release_type);
         CREATE INDEX idx_janaushadhi_salt_release ON janaushadhi_generics(canonical_salt_key, release_type);
         PRAGMA journal_mode = DELETE;
         PRAGMA optimize;",
    )
    .map_err(|error| error.to_string())?;
    conn.execute_batch("VACUUM").map_err(|error| error.to_string())?;
    drop(conn);

    let db_bytes = fs::metadata(&db_path).map_err(|error| error.to_string())?.len();
    let db_bytes_vec = fs::read(&db_path).map_err(|error| error.to_string())?;
    let compressed = compress_zstd(&db_bytes_vec, 19)?;
    fs::write(&zst_path, &compressed).map_err(|error| error.to_string())?;

    let sha256_db = sha256_hex(&db_bytes_vec);
    let sha256_zst = sha256_hex(&compressed);
    let manifest = Manifest {
        schema_version: 2,
        version: version.to_string(),
        repo: repo.to_string(),
        download_url: format!(
            "https://github.com/{repo}/releases/download/db-latest/medicines.db.zst"
        ),
        sha256_zst: sha256_zst.clone(),
        sha256_db: sha256_db.clone(),
        compressed_bytes: compressed.len() as u64,
        uncompressed_bytes: db_bytes,
        brand_count: brands.len(),
        alias_count,
        generic_count: generics.len(),
        built_at: Utc::now().to_rfc3339(),
    };
    fs::write(
        out_dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let mut sums = String::new();
    for (file, hash) in [
        ("medicines.db", &sha256_db),
        ("medicines.db.zst", &sha256_zst),
    ] {
        sums.push_str(&format!("{}  {}\n", hash, file));
    }
    fs::write(out_dir.join("SHA256SUMS.txt"), sums).map_err(|error| error.to_string())?;
    write_conflicts(&out_dir.join("conflicts_summary.md"), conflicts)?;
    fs::write(
        out_dir.join("build_stats.json"),
        serde_json::to_string_pretty(source_counts).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;

    Ok(BuildReport {
        brand_count: brands.len(),
        alias_count,
        generic_count: generics.len(),
        db_bytes,
        zst_bytes: compressed.len() as u64,
        sha256_db,
        sha256_zst,
    })
}

#[derive(Debug, Clone)]
pub struct VerifyResult {
    pub brand: String,
    pub found: bool,
    pub elapsed_ms: f64,
}

pub fn verify_brands(db_path: &Path, required: &[&str]) -> Result<Vec<VerifyResult>, String> {
    let conn = Connection::open(db_path).map_err(|error| error.to_string())?;
    let mut results = Vec::new();
    for name in required {
        let started = Instant::now();
        let norm = brand_name_norm(name);
        let alias = brand_core_alias(name);
        let found: Option<String> = conn
            .query_row(
                "SELECT brand_name FROM (
                    SELECT brand_name, id FROM brands WHERE brand_name_norm = ?1
                    UNION ALL
                    SELECT brand_name, id FROM brands WHERE brand_core_alias = ?2
                    UNION ALL
                    SELECT b.brand_name, b.id FROM brand_aliases a
                        JOIN brands b ON b.id = a.brand_id WHERE a.alias_norm = ?1
                 ) LIMIT 1",
                params![norm, alias],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| error.to_string())?;
        results.push(VerifyResult {
            brand: (*name).to_string(),
            found: found.is_some(),
            elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
        });
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zstd_round_trip_and_sha256() {
        let payload = b"DawaLens medicines database".repeat(1000);
        let compressed = compress_zstd(&payload, 19).unwrap();
        assert!(compressed.len() < payload.len());
        assert_eq!(decompress_zstd(&compressed).unwrap(), payload);
        assert_eq!(sha256_hex(&payload), sha256_hex(&payload));
    }
}
