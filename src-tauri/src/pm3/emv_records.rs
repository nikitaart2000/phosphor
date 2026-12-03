//! Allowlisted presentation of `emv reader` results. Raw payment data never
//! leaves the backend through this API and is not attached to saved cards.
use super::output_parser::strip_ansi;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct RecordDetails {
    pub fields: BTreeMap<String, String>,
    pub partial: bool,
    pub records: Vec<super::emv_trace::Record>,
}

pub fn parse(output: &str) -> Result<RecordDetails, &'static str> {
    let clean = strip_ansi(output);
    let mut fields = BTreeMap::new();
    let mut record_field_found = false;
    for line in clean.lines() {
        let line = line
            .trim()
            .strip_prefix("[=]")
            .unwrap_or(line.trim())
            .trim();
        let Some((name, value)) = line.split_once("..") else {
            continue;
        };
        let value = value.trim_start_matches('.').trim();
        if value.is_empty() {
            continue;
        }
        let name = name.trim();
        let key = match name {
            "Application" => "Application",
            "Label" => "Label",
            "Language" => "Language",
            "Currency Code" => "Currency",
            "Effective date" => "Effective date",
            "Expiration date" | "Expiry date" => "Expiry date",
            "Cardhold Name" | "CardHolder" => "Cardholder",
            "PAN" => "Card number",
            _ => continue,
        };
        let value = if name == "PAN" {
            let digits: String = value.chars().filter(|c| c.is_ascii_digit()).collect();
            if !(12..=19).contains(&digits.len()) {
                continue;
            }
            digits
        } else {
            value
                .chars()
                .filter(|c| !c.is_control())
                .take(128)
                .collect()
        };
        if matches!(
            key,
            "Card number" | "Cardholder" | "Expiry date" | "Effective date" | "Currency"
        ) {
            record_field_found = true;
        }
        fields.insert(key.to_string(), value);
    }
    let records = super::emv_trace::parse(output);
    if !record_field_found && records.is_empty() {
        return Err("No readable record fields returned. Keep the card on the reader; this card may not expose records through this client.");
    }
    let lower = clean.to_lowercase();
    let partial = ["time out", "timeout", "error", "failed"]
        .iter()
        .any(|word| lower.contains(word));
    let partial = partial
        || records
            .iter()
            .any(|record| record.status.as_deref() != Some("9000") || record.parse_error.is_some());
    Ok(RecordDetails {
        fields,
        partial,
        records,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shows_full_pan_and_drops_tracks_and_security_fields() {
        let result = parse("[=] Label........ TEST\n[=] PAN........ 1234 5678 9012 3456\n[=] Expiration date..... 2030-01-31\n[=] Track 2..... synthetic-secret\n[=] CVV / iCvv..... 999\n[=] Pin verification value.... 1234\n[=] Unknown.... hidden").unwrap();
        let json = serde_json::to_string(&result).unwrap();
        assert_eq!(result.fields["Card number"], "1234567890123456");
        for secret in [
            "synthetic-secret",
            "999",
            "hidden",
            "Pin verification",
        ] {
            assert!(!json.contains(secret));
        }
        assert!(!result.partial);
    }
    #[test]
    fn accepts_available_fields_without_pan_and_marks_partial() {
        let result =
            parse("[=] Cardhold Name.... TEST PERSON\n[!] command execution time out").unwrap();
        assert_eq!(result.fields["Cardholder"], "TEST PERSON");
        assert!(!result.fields.contains_key("Card number"));
        assert!(result.partial);
    }
    #[test]
    fn directory_only_or_invalid_pan_is_not_record_success() {
        for output in [
            "",
            "[=] Label.... TEST\n[=] Application.... TEST",
            "[=] PAN.... 1234",
            "[=] PAN.... 123456789012345678901",
        ] {
            assert!(parse(output).is_err());
        }
    }
    #[test]
    fn refused_records_remain_visible_without_summary_fields() {
        let result = parse("[+] >>>> 00 B2 01 0C 00\n[+] <<<< 69 85").unwrap();
        assert!(result.fields.is_empty());
        assert!(result.partial);
        assert_eq!(result.records[0].status.as_deref(), Some("6985"));
    }
    #[test]
    fn interrupted_read_retains_the_pending_query() {
        let result =
            parse("[+] >>>> 00 B2 01 0C 00\n[!] EMV reader timeout; partial output").unwrap();
        assert!(result.partial);
        assert_eq!(result.records[0].status, None);
    }
}
