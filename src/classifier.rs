//! Deterministic plain-category and short purpose mapping.

pub const CATEGORIES: &[&str] = &[
    "Blood Pressure (BP)",
    "Sugar (Diabetes)",
    "Acidity / Gas",
    "Fever / Pain",
    "Cholesterol",
    "Thyroid",
    "Allergy / Cold",
    "Antibiotic (Infection)",
    "Vitamin / Supplement",
    "Heart / Blood Thinner",
    "Other / General",
];

const RULES: &[(&[&str], &str, &str)] = &[
    (&["telmisartan", "amlodipine", "losartan", "metoprolol"], "Blood Pressure (BP)", "Lowers high blood pressure and protects the heart and kidneys."),
    (&["metformin", "glimepiride", "gliclazide", "insulin"], "Sugar (Diabetes)", "Controls type 2 blood sugar when diet and exercise are not enough."),
    (&["pantoprazole", "rabeprazole", "ranitidine", "domperidone", "omeprazole"], "Acidity / Gas", "Reduces excess stomach acid and relieves acidity and heartburn."),
    (&["paracetamol", "ibuprofen", "diclofenac", "nimesulide", "acetaminophen"], "Fever / Pain", "Reduces fever and relieves mild to moderate body pain."),
    (&["atorvastatin", "rosuvastatin", "simvastatin"], "Cholesterol", "Lowers bad cholesterol to reduce the risk of heart attack and stroke."),
    (&["levothyroxine", "thyroxine"], "Thyroid", "Replaces thyroid hormone in underactive thyroid disease."),
    (&["montelukast", "cetirizine", "levocetirizine", "fexofenadine", "chlorpheniramine", "phenylephrine"], "Allergy / Cold", "Controls allergy and cold symptoms such as sneezing and a blocked nose."),
    (&["amoxicillin", "clavulanate", "azithromycin", "metronidazole", "cefixime", "ciprofloxacin", "rifaximin"], "Antibiotic (Infection)", "Treats bacterial infections when taken for the full prescribed course."),
    (&["calcium", "vitamin", "multivitamin", "zinc", "ascorbic"], "Vitamin / Supplement", "Supports daily nutrition healthy bones and immunity."),
    (&["aspirin", "clopidogrel", "warfarin"], "Heart / Blood Thinner", "Helps prevent blood clots heart attack and stroke."),
];

pub fn condense(text: &str, max_chars: usize) -> String {
    let cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.chars().count() <= max_chars {
        return cleaned;
    }
    let mut out = String::new();
    for word in cleaned.split_whitespace() {
        if out.chars().count() + word.chars().count() + 1 > max_chars {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Returns (plain_category, common_use_en). Source text is preferred when clear.
pub fn classify(salt_key: &str, use_text: &str, therapeutic_class: &str) -> (String, String) {
    let haystack = format!("{} {} {}", salt_key, use_text, therapeutic_class).to_lowercase();
    for (needles, category, fallback_use) in RULES {
        if needles.iter().any(|needle| haystack.contains(needle)) {
            let purpose = if use_text.trim().is_empty() {
                fallback_use.to_string()
            } else {
                condense(use_text, 160)
            };
            return (category.to_string(), purpose);
        }
    }
    (
        CATEGORIES[10].to_string(),
        if use_text.trim().is_empty() {
            "Use as directed by your doctor or pharmacist.".to_string()
        } else {
            condense(use_text, 160)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_lasa_strips_by_salt() {
        let (category, _) = classify("telmisartan40mg", "", "Angiotensin receptor blocker");
        assert_eq!(category, "Blood Pressure (BP)");
        let (category, _) = classify("metformin500mg+glimepiride2mg", "", "");
        assert_eq!(category, "Sugar (Diabetes)");
    }

    #[test]
    fn condenses_long_use_text() {
        let text = "This medicine is used for the treatment of high blood pressure in adults and children above six years of age and also protects the kidneys over the long term";
        let condensed = condense(text, 160);
        assert!(condensed.chars().count() <= 160);
    }
}
