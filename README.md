# dawalens-db

Builds the compact, mobile-ready `medicines.db` used by DawaLens. Raw Kaggle/Hugging Face datasets are downloaded in CI and are never committed.

## Pipeline

1. Four source datasets are downloaded by GitHub Actions into `raw/`:
   - `mohamedshuhaib/healtcare-dataset` (All India pharmaceutical backbone)
   - `gshreya5/apollo-pharmacy-drug-details-india` (retail strip names)
   - `prothomeshmistry/1mg-medicine-dataset` (fresh pricing/uses/safety)
   - `dmedhi/indian-medicines` parquet (converted to CSV by `scripts/export_hf_parquet.py`)
2. `data/custom_overrides.csv` supplies verified Round 1 strips.
3. `src/normalizer.rs` derives canonical brand aliases, salt keys and release types.
4. `src/merger.rs` merges fields by authority with consensus counting and writes a conflict audit.
5. `src/classifier.rs` assigns elderly-friendly `plain_category` and short `common_use_en`.
6. `src/builder.rs` writes SQLite + external-content FTS5, compresses with Zstd level 19 (standard window), and emits `manifest.json` + `SHA256SUMS.txt`.

Field priority: `custom_overrides (5) > 1mg (4) > apollo (3) > hf (2) > all_india (1)`.
Display-name priority differs: `override > apollo > 1mg > hf > all_india`. Price priority prefers `override > 1mg > all_india`. SR and IR are never merged.

## Local build

```powershell
cargo test
cargo run --release -- `
  --all-india ./raw/all_india `
  --apollo ./raw/apollo `
  --onemg ./raw/onemg `
  --hf ./raw/hf `
  --janaushadhi ./data/janaushadhi.csv `
  --overrides ./data/custom_overrides.csv `
  --out-dir ./dist `
  --version local `
  --repo dawalens/dawalens-db `
  --verify
```

Each source flag accepts a file or a directory of CSVs and can be repeated. `--verify` asserts `Sumo`, `Dolo 650`, `Telma 40`, `Telma-H`, `Pan 40`, `Pan-D` and `Glycomet 500 SR` resolve in under 15 ms.

## Outputs

- `dist/medicines.db` — SQLite with `brands`, `brand_aliases`, `brands_fts`, `janaushadhi_generics`
- `dist/medicines.db.zst` — Zstd level 19, standard window (Android-friendly for pure-Rust `ruzstd`)
- `dist/manifest.json` — `schema_version: 2`, checksums, counts, download URL, build time
- `dist/SHA256SUMS.txt`, `dist/conflicts_summary.md`, `dist/build_stats.json`

Published to the `db-latest` GitHub Release by `.github/workflows/build-and-release-db.yml`.
