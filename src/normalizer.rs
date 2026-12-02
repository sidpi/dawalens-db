//! Canonical brand, salt, strength and release normalization. Pure Rust.

const NOISE: &[&str] = &["ip", "bp", "usp", "eq", "to", "equivalent", "anhydrous"];
const RELEASE_TOKENS: &[&str] = &["sr", "er", "xr", "cr", "pr", "mr", "xl", "dt", "md", "od", "ir"];
const PACK_NOISE: &[&str] = &[
    "tablet", "tab", "tabs", "capsule", "cap", "caps", "strip", "strips", "of",
    "syrup", "gel", "ointment", "cream", "injection", "inj", "drops", "ip", "bp",
    "usp", "10s", "15s", "20s", "30s", "60s", "ml", "pack",
];

pub fn clean_text(input: &str) -> String {
    let mut out = String::new();
    for ch in input.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() || ch == '+' || ch == '.' {
            out.push(ch);
        } else {
            out.push(' ');
        }
    }
    out
}

/// "500 mg" -> "500mg", "0.5 g" -> "500mg", "1000 mcg" -> "1mg".
fn normalize_strengths(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() || chars[i] == '.' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let number: String = chars[start..i].iter().collect();
            let mut j = i;
            while j < chars.len() && chars[j] == ' ' {
                j += 1;
            }
            let unit_start = j;
            while j < chars.len() && chars[j].is_ascii_alphabetic() {
                j += 1;
            }
            let unit: String = chars[unit_start..j].iter().collect();
            let unit = unit.to_lowercase();
            let canonical_unit = match unit.as_str() {
                "g" | "gm" | "mg" => Some("mg"),
                "mcg" | "ug" => Some("mcg"),
                "iu" | "units" => Some("iu"),
                "ml" => Some("ml"),
                _ => None,
            };
            match canonical_unit {
                None => {
                    out.push_str(&number);
                    i = j.max(start + number.chars().count());
                }
                Some(canonical) => {
                    let value: f64 = number.parse().unwrap_or(0.0);
                    let (scaled, final_unit) = if unit == "g" || unit == "gm" {
                        (value * 1000.0, "mg")
                    } else if canonical == "mcg" && value >= 1000.0 && value % 1000.0 == 0.0 {
                        (value / 1000.0, "mg")
                    } else {
                        (value, canonical)
                    };
                    if scaled.fract() == 0.0 {
                        out.push_str(&format!("{}", scaled as i64));
                    } else {
                        out.push_str(&format!("{}", scaled));
                    }
                    out.push_str(final_unit);
                    i = j;
                }
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn apply_salt_synonyms(value: &str) -> String {
    let mut out = value.to_string();
    for (from, to) in [
        ("acetaminophen", "paracetamol"),
        ("metformin hydrochloride", "metformin"),
        ("metformin hcl", "metformin"),
        ("amoxycillin", "amoxicillin"),
        ("clavulanic acid", "clavulanate"),
        ("potassium clavulanate", "clavulanate"),
    ] {
        out = out.replace(from, to);
    }
    out
}

/// Salt-only join key. Order of a multi-salt tuple never changes the result.
pub fn canonical_salt(input: &str) -> String {
    let normalized = normalize_strengths(&clean_text(input));
    let mut parts = Vec::new();
    for part in normalized.split('+') {
        let words: Vec<&str> = part
            .split_whitespace()
            .filter(|word| !NOISE.contains(word) && !RELEASE_TOKENS.contains(word))
            .collect();
        if words.is_empty() {
            continue;
        }
        let synonyms = apply_salt_synonyms(&words.join(" "));
        let normalized_words: Vec<&str> = synonyms.split_whitespace().collect();
        let mut names: Vec<&str> = normalized_words
            .iter()
            .copied()
            .filter(|word| !word.chars().any(|ch| ch.is_ascii_digit()))
            .collect();
        let mut strengths: Vec<&str> = normalized_words
            .iter()
            .copied()
            .filter(|word| word.chars().any(|ch| ch.is_ascii_digit()))
            .collect();
        names.sort_unstable();
        strengths.sort_unstable();
        names.extend(strengths);
        parts.push(names.join("").replace(' ', ""));
    }
    parts.sort();
    parts.join("+")
}

/// Release type is NEVER part of the salt key; default is IR.
pub fn release_type(input: &str) -> String {
    for word in clean_text(input).split_whitespace() {
        for token in RELEASE_TOKENS {
            if word == *token && *token != "ir" {
                return token.to_uppercase();
            }
        }
    }
    "IR".to_string()
}

pub fn brand_name_norm(input: &str) -> String {
    clean_text(input).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Clean retail core alias: packaging noise is removed, LASA suffixes survive.
pub fn brand_core_alias(input: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for token in brand_name_norm(input).split_whitespace() {
        if token == "s" {
            if words
                .last()
                .is_some_and(|value| value.chars().all(|ch| ch.is_ascii_digit()))
            {
                words.pop();
            }
            continue;
        }
        if PACK_NOISE.contains(&token) {
            continue;
        }
        if token.ends_with("mg") || token.ends_with("mcg") || token.ends_with("ml") {
            continue;
        }
        words.push(token.to_string());
    }
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn salt_order_and_units_normalize() {
        assert_eq!(
            canonical_salt("Nimesulide 100mg + Paracetamol 325mg"),
            canonical_salt("Paracetamol 325mg + Nimesulide 100mg")
        );
        assert_eq!(canonical_salt("0.5 g Paracetamol"), "paracetamol500mg");
        assert_eq!(canonical_salt("Levothyroxine 1000 mcg"), "levothyroxine1mg");
        assert_eq!(
            canonical_salt("Metformin HCl 500mg SR"),
            "metformin500mg"
        );
    }

    #[test]
    fn release_type_is_separate_from_salt() {
        assert_eq!(release_type("Glycomet 500 SR"), "SR");
        assert_eq!(release_type("Telma-H"), "IR");
    }

    #[test]
    fn brand_core_alias_preserves_lasa_suffixes() {
        assert_eq!(brand_core_alias("SUMO TAB 15'S"), "sumo");
        assert_eq!(brand_core_alias("Sumo 100mg/325mg Tablet"), "sumo");
        assert_ne!(brand_core_alias("Telma-H"), brand_core_alias("Telma 40"));
        assert_ne!(
            brand_core_alias("Glycomet-GP 2"),
            brand_core_alias("Glycomet 500 SR")
        );
    }
}
