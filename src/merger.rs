//! Multi-source field-level authority merge and conflict audit.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use csv::StringRecord;

use crate::classifier::classify;
use crate::normalizer::{brand_core_alias, brand_name_norm, canonical_salt, release_type};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    AllIndia,
    Hf,
    Apollo,
    OneMg,
    Override,
}

impl Source {
    pub fn priority(self) -> u8 {
        match self {
            Source::AllIndia => 1,
            Source::Hf => 2,
            Source::Apollo => 3,
            Source::OneMg => 4,
            Source::Override => 5,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Source::AllIndia => "all_india",
            Source::Hf => "hf",
            Source::Apollo => "apollo",
            Source::OneMg => "1mg",
            Source::Override => "override",
        }
    }

    fn display_rank(self) -> u8 {
        match self {
            Source::Override => 5,
            Source::Apollo => 4,
            Source::OneMg => 3,
            Source::Hf => 2,
            Source::AllIndia => 1,
        }
    }

    fn price_rank(self) -> u8 {
        match self {
            Source::Override => 5,
            Source::OneMg => 4,
            Source::AllIndia => 3,
            Source::Apollo => 2,
            Source::Hf => 1,
        }
    }

    fn use_rank(self) -> u8 {
        match self {
            Source::Override => 5,
            Source::OneMg => 4,
            Source::Hf => 3,
            Source::AllIndia => 2,
            Source::Apollo => 1,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SourceRow {
    pub source: Source,
    pub brand_name: String,
    pub manufacturer: String,
    pub price_inr: f64,
    pub pack_size: String,
    pub composition: String,
    pub release_type: String,
    pub dosage_form: String,
    pub therapeutic_class: String,
    pub common_use_en: String,
    pub safety_caution: Option<String>,
}

impl SourceRow {
    pub fn key(&self) -> MergeKey {
        MergeKey {
            alias: brand_core_alias(&self.brand_name),
            salt: canonical_salt(&self.composition),
            release: release_type(&format!("{} {}", self.brand_name, self.release_type)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct MergeKey {
    pub alias: String,
    pub salt: String,
    pub release: String,
}

#[derive(Debug, Clone)]
pub struct MergedBrand {
    pub brand_name: String,
    pub brand_name_norm: String,
    pub brand_core_alias: String,
    pub manufacturer: String,
    pub price_inr: f64,
    pub pack_size: String,
    pub canonical_salt_key: String,
    pub raw_composition: String,
    pub release_type: String,
    pub dosage_form: String,
    pub therapeutic_class: String,
    pub plain_category: String,
    pub common_use_en: String,
    pub safety_caution: Option<String>,
    pub source_count: i32,
    pub sources_mask: String,
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Conflict {
    pub brand_name_norm: String,
    pub salt_keys: Vec<String>,
    pub sources: Vec<String>,
}

fn best_by<'a, F>(rows: &'a [&SourceRow], rank: F) -> &'a SourceRow
where
    F: Fn(Source) -> u8,
{
    rows.iter()
        .copied()
        .max_by_key(|row| (rank(row.source), row.price_inr > 0.0))
        .expect("merge groups are never empty")
}

pub fn merge(rows: Vec<SourceRow>) -> (Vec<MergedBrand>, Vec<Conflict>) {
    let mut groups: BTreeMap<MergeKey, Vec<&SourceRow>> = BTreeMap::new();
    for row in &rows {
        groups.entry(row.key()).or_default().push(row);
    }

    let mut brands = Vec::with_capacity(groups.len());
    for (key, group) in groups {
        let name_row = best_by(&group, Source::display_rank);
        let priced: Vec<&SourceRow> = group
            .iter()
            .copied()
            .filter(|row| row.price_inr > 0.0)
            .collect();
        let price_row = if priced.is_empty() {
            group[0]
        } else {
            best_by(&priced, Source::price_rank)
        };
        let used: Vec<&SourceRow> = group
            .iter()
            .copied()
            .filter(|row| !row.common_use_en.trim().is_empty())
            .collect();
        let use_row = if used.is_empty() {
            group[0]
        } else {
            best_by(&used, Source::use_rank)
        };
        let authority = best_by(&group, Source::priority);
        let (plain_category, common_use_en) = classify(
            &key.salt,
            &use_row.common_use_en,
            &authority.therapeutic_class,
        );

        let sources: BTreeSet<Source> = group.iter().map(|row| row.source).collect();
        let sources_mask = sources
            .iter()
            .rev()
            .map(|source| source.name())
            .collect::<Vec<_>>()
            .join(",");

        let mut aliases = BTreeSet::new();
        for row in &group {
            aliases.insert(brand_name_norm(&row.brand_name));
            aliases.insert(brand_core_alias(&row.brand_name));
        }
        aliases.remove("");
        let brand_name_norm_value = brand_name_norm(&name_row.brand_name);

        brands.push(MergedBrand {
            brand_name: name_row.brand_name.clone(),
            brand_name_norm: brand_name_norm_value,
            brand_core_alias: key.alias.clone(),
            manufacturer: authority.manufacturer.clone(),
            price_inr: price_row.price_inr,
            pack_size: authority.pack_size.clone(),
            canonical_salt_key: key.salt.clone(),
            raw_composition: authority.composition.clone(),
            release_type: key.release.clone(),
            dosage_form: authority.dosage_form.clone(),
            therapeutic_class: authority.therapeutic_class.clone(),
            plain_category,
            common_use_en,
            safety_caution: group
                .iter()
                .filter_map(|row| row.safety_caution.as_ref())
                .next()
                .cloned(),
            source_count: sources.len() as i32,
            sources_mask,
            aliases: aliases.into_iter().collect(),
        });
    }

    let mut by_name: BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)> = BTreeMap::new();
    for row in &rows {
        let entry = by_name
            .entry(brand_name_norm(&row.brand_name))
            .or_default();
        entry.0.insert(canonical_salt(&row.composition));
        entry.1.insert(row.source.name().to_string());
    }
    let mut conflicts = Vec::new();
    for (name, (salts, sources)) in by_name {
        if salts.len() > 1 {
            conflicts.push(Conflict {
                brand_name_norm: name,
                salt_keys: salts.into_iter().collect(),
                sources: sources.into_iter().collect(),
            });
        }
    }
    conflicts.sort_by(|a, b| b.salt_keys.len().cmp(&a.salt_keys.len()));
    conflicts.truncate(50);

    (brands, conflicts)
}

fn normalize_header(value: &str) -> String {
    let mut out = String::new();
    let mut previous_underscore = false;
    for ch in value.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            previous_underscore = false;
        } else if !previous_underscore {
            out.push('_');
            previous_underscore = true;
        }
    }
    out.trim_matches('_').to_string()
}

fn find_column(headers: &StringRecord, candidates: &[&str]) -> Option<usize> {
    let normalized: Vec<String> = headers.iter().map(normalize_header).collect();
    for candidate in candidates {
        if let Some(index) = normalized.iter().position(|value| value == candidate) {
            return Some(index);
        }
    }
    for candidate in candidates {
        if let Some(index) = normalized.iter().position(|value| value.contains(candidate)) {
            return Some(index);
        }
    }
    None
}

fn field<'a>(record: &'a StringRecord, index: Option<usize>) -> &'a str {
    index
        .and_then(|index| record.get(index))
        .unwrap_or("")
        .trim()
}

fn parse_price(value: &str) -> f64 {
    let digits: String = value
        .chars()
        .filter(|ch| ch.is_ascii_digit() || *ch == '.')
        .collect();
    digits.parse::<f64>().unwrap_or(0.0)
}

fn row_from_record(record: &StringRecord, headers: &StringRecord, source: Source) -> SourceRow {
    let brand = field(
        record,
        find_column(headers, &["brand_name", "medicine_name", "drug_name", "product_name", "item_name", "name", "brand", "medicine", "drug"]),
    );
    let composition = field(
        record,
        find_column(headers, &["salt_composition", "canonical_composition", "composition", "salt_s", "salts", "salt", "active_ingredient", "ingredients", "generic", "chemical", "substance"]),
    );
    let composition = if composition.is_empty() {
        brand.to_string()
    } else {
        composition.to_string()
    };
    let release = field(
        record,
        find_column(headers, &["release_type", "release", "release_form"]),
    );
    let caution = field(
        record,
        find_column(headers, &["safety_caution", "safety_advice", "precautions", "caution", "warning", "contraindications", "side_effects"]),
    );
    SourceRow {
        source,
        brand_name: brand.to_string(),
        manufacturer: field(
            record,
            find_column(headers, &["manufacturer_name", "manufacturer", "company_name", "company", "mfg", "brand_owner"]),
        )
        .to_string(),
        price_inr: parse_price(field(
            record,
            find_column(headers, &["price_inr", "mrp", "retail_price", "unit_price", "price", "cost"]),
        )),
        pack_size: field(
            record,
            find_column(headers, &["pack_size", "packaging", "pack", "strip_size", "quantity", "size"]),
        )
        .to_string(),
        composition,
        release_type: release.to_string(),
        dosage_form: field(
            record,
            find_column(headers, &["dosage_form", "product_form", "presentation", "form", "type"]),
        )
        .to_string(),
        therapeutic_class: field(
            record,
            find_column(headers, &["therapeutic_class", "therapeutic", "drug_class", "indication_class", "category", "class"]),
        )
        .to_string(),
        common_use_en: field(
            record,
            find_column(headers, &["common_use_en", "uses", "use", "indications", "purpose", "treatment", "used_for", "description", "details"]),
        )
        .to_string(),
        safety_caution: if caution.is_empty() { None } else { Some(caution.to_string()) },
    }
}

fn read_csv_file(path: &Path, source: Source) -> Result<Vec<SourceRow>, String> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path)
        .map_err(|error| format!("{:?}: {error}", path))?;
    let headers = reader.headers().map_err(|error| error.to_string())?.clone();
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|error| error.to_string())?;
        let row = row_from_record(&record, &headers, source);
        if row.brand_name.is_empty() || row.composition.is_empty() {
            continue;
        }
        rows.push(row);
    }
    Ok(rows)
}

/// Accept either a single CSV file or a directory containing CSV files.
pub fn read_source(path: &Path, source: Source) -> Result<Vec<SourceRow>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    if path.is_file() {
        return read_csv_file(path, source);
    }
    let mut files: Vec<_> = walkdir::WalkDir::new(path)
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry.file_type().is_file()
                && entry.path().extension().and_then(|ext| ext.to_str()) == Some("csv")
        })
        .map(|entry| entry.into_path())
        .collect();
    files.sort();
    let mut rows = Vec::new();
    for file in files {
        rows.extend(read_csv_file(&file, source)?);
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(source: Source, brand: &str, price: f64, use_text: &str, composition: &str) -> SourceRow {
        SourceRow {
            source,
            brand_name: brand.to_string(),
            manufacturer: "Test".to_string(),
            price_inr: price,
            pack_size: "10 tablets".to_string(),
            composition: composition.to_string(),
            release_type: String::new(),
            dosage_form: "Tablet".to_string(),
            therapeutic_class: String::new(),
            common_use_en: use_text.to_string(),
            safety_caution: None,
        }
    }

    #[test]
    fn field_level_priority_and_consensus_count() {
        let rows = vec![
            row(Source::AllIndia, "SUMO TAB 15'S", 10.0, "", "Nimesulide 100mg + Paracetamol 325mg"),
            row(Source::OneMg, "Sumo 100mg/325mg Tablet", 42.5, "Relieves pain", "Nimesulide 100mg + Paracetamol 325mg"),
            row(Source::Apollo, "Sumo Tablet", 30.0, "", "Nimesulide 100mg + Paracetamol 325mg"),
        ];
        let (brands, _) = merge(rows);
        assert_eq!(brands.len(), 1);
        assert_eq!(brands[0].brand_name, "Sumo Tablet");
        assert!((brands[0].price_inr - 42.5).abs() < f64::EPSILON);
        assert_eq!(brands[0].common_use_en, "Relieves pain");
        assert_eq!(brands[0].source_count, 3);
        assert_eq!(brands[0].brand_core_alias, "sumo");
    }

    #[test]
    fn sr_and_ir_never_merge() {
        let rows = vec![
            row(Source::Apollo, "Metformin 500 SR", 20.0, "", "Metformin HCl 500mg"),
            row(Source::OneMg, "Metformin 500 IR", 10.0, "", "Metformin HCl 500mg"),
        ];
        let (brands, _) = merge(rows);
        assert_eq!(brands.len(), 2);
        assert_ne!(brands[0].release_type, brands[1].release_type);
    }
}
