//! Correlate READ RECORD requests and responses; expose only sanitized TLV values.
use super::{emv::tlvs, output_parser::strip_ansi};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Record {
    pub application: Option<String>,
    pub sfi: u8,
    pub record: u8,
    pub status: Option<String>,
    pub message: String,
    pub tags: Vec<Tag>,
    pub parse_error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Tag {
    pub tag: String,
    pub name: String,
    pub length: usize,
    pub value: String,
    pub depth: usize,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

fn bytes(text: &str) -> Option<Vec<u8>> {
    text.split_whitespace()
        .map(|token| {
            if token.len() == 2 {
                u8::from_str_radix(token, 16).ok()
            } else {
                None
            }
        })
        .collect()
}

pub fn parse(output: &str) -> Vec<Record> {
    let clean = strip_ansi(output);
    let mut records: Vec<Record> = Vec::new();
    let mut pending: Option<Record> = None;
    let mut application = None;
    for line in clean.lines() {
        if let Some((_, request)) = line.split_once(">>>> ") {
            if let Some(record) = pending.take() {
                records.push(record);
            }
            let Some(request) = bytes(request) else {
                continue;
            };
            if request.len() >= 5 && request[..3] == [0x00, 0xa4, 0x04] {
                application = None;
                let length = request[4] as usize;
                if (5..=16).contains(&length) && request.len() >= 5 + length {
                    let aid = &request[5..5 + length];
                    if aid != b"2PAY.SYS.DDF01" && aid != b"1PAY.SYS.DDF01" {
                        application = Some(hex(aid));
                    }
                }
            }
            if request.len() >= 4 && request[..2] == [0x00, 0xb2] && request[3] & 7 == 4 {
                let sfi = request[3] >> 3;
                if (1..=30).contains(&sfi) && request[2] != 0 {
                    pending = Some(Record {
                        application: application.clone(),
                        sfi,
                        record: request[2],
                        status: None,
                        message: "No response captured".into(),
                        tags: Vec::new(),
                        parse_error: None,
                    });
                }
            }
        } else if let Some((_, response)) = line.split_once("<<<< ") {
            let Some(mut record) = pending.take() else {
                continue;
            };
            match bytes(response).filter(|b| b.len() >= 2) {
                Some(response) => {
                    let status = &response[response.len() - 2..];
                    record.status = Some(hex(status));
                    record.message = status_message(status).into();
                    if status == [0x90, 0x00] {
                        match decode_tags(&response[..response.len() - 2], 0) {
                            Ok(tags) => record.tags = tags,
                            Err(error) => record.parse_error = Some(error),
                        }
                    }
                }
                None => {
                    record.message = "Malformed response captured".into();
                }
            }
            records.push(record);
        }
    }
    if let Some(record) = pending {
        records.push(record);
    }
    records
}

fn status_message(status: &[u8]) -> &'static str {
    match status {
        [0x90, 0x00] => "Read successful",
        [0x6a, 0x82] => "File or application not found",
        [0x6a, 0x83] => "Record not found",
        [0x69, 0x82] => "Security status not satisfied",
        [0x69, 0x85] => "Conditions of use not satisfied",
        [0x6d, 0x00] => "Instruction not supported",
        [0x62, _] | [0x63, _] => "Card returned a warning",
        _ => "Card returned a non-success status",
    }
}

fn decode_tags(data: &[u8], depth: usize) -> Result<Vec<Tag>, String> {
    if depth > 8 {
        return Err("TLV nesting exceeds display limit".into());
    }
    let mut tags = Vec::new();
    for (tag, value) in tlvs(data)? {
        let tag_hex = format!("{tag:02X}");
        let first_byte = u8::from_str_radix(&tag_hex[..2], 16).map_err(|_| "Invalid tag")?;
        let constructed = first_byte & 0x20 != 0;
        tags.push(Tag {
            tag: tag_hex,
            name: tag_name(tag).into(),
            length: value.len(),
            depth,
            value: if constructed {
                "Template".into()
            } else {
                display_value(tag, value)
            },
        });
        if constructed {
            tags.extend(decode_tags(value, depth + 1)?);
        }
    }
    Ok(tags)
}

fn tag_name(tag: u32) -> &'static str {
    match tag {
        0x70 => "Record template",
        0x77 => "Response template",
        0x5a => "Primary account number",
        0x5f20 => "Cardholder name",
        0x5f24 => "Expiration date",
        0x5f25 => "Effective date",
        0x5f28 => "Issuer country code",
        0x5f2a => "Transaction currency code",
        0x5f34 => "PAN sequence number",
        0x9f42 => "Application currency code",
        0x4f | 0x84 => "Application identifier",
        0x50 => "Application label",
        0x5f2d => "Language preference",
        0x82 => "Application interchange profile",
        0x94 => "Application file locator",
        0x8c => "Card risk management data list 1",
        0x8d => "Card risk management data list 2",
        0x8e => "Cardholder verification rules",
        0x9f07 => "Application usage control",
        0x9f08 => "Application version",
        0x9f0d | 0x9f0e | 0x9f0f => "Issuer action code",
        0x90 => "Issuer public key certificate",
        0x9f46 => "ICC public key certificate",
        0x9f32 | 0x9f47 => "Public key exponent",
        0x92 | 0x9f48 => "Public key remainder",
        0x9f4a => "Static data authentication tag list",
        0x56 | 0x57 | 0x9f6b => "Track data",
        0x9f10 => "Issuer application data",
        0x9f26 => "Application cryptogram",
        _ => "Other EMV tag",
    }
}

fn display_value(tag: u32, value: &[u8]) -> String {
    match tag {
        0x5a => {
            let digits = hex(value).trim_end_matches('F').to_string();
            if !(12..=19).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
                "Invalid PAN encoding".into()
            } else {
                digits
            }
        }
        0x50 | 0x5f20 | 0x5f2d => value
            .iter()
            .take(128)
            .map(|&b| {
                if (0x20..=0x7e).contains(&b) {
                    b as char
                } else {
                    '\u{fffd}'
                }
            })
            .collect(),
        // Only explicitly understood fields expose bytes; unknown/issuer fields
        // may contain payment credentials even when they have unfamiliar tags.
        0x4f | 0x84 | 0x5f24 | 0x5f25 | 0x5f28 | 0x5f2a | 0x5f34 | 0x9f42 | 0x82 | 0x94 | 0x8c
        | 0x8d | 0x8e | 0x9f07 | 0x9f08 | 0x9f0d | 0x9f0e | 0x9f0f | 0x90 | 0x9f46 | 0x9f32
        | 0x9f47 | 0x92 | 0x9f48 | 0x9f4a => hex(value),
        _ => "Value hidden".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn correlates_multiple_records_and_preserves_refusal_status() {
        let output = "[+] >>>> 00 A4 04 00 05 F0 01 02 03 04\n[+] <<<< 90 00\n[+] >>>> 00 B2 01 14 00\n[+] <<<< 70 05 5F 24 02 30 01 90 00\n[+] >>>> 00 B2 02 14 00\n[+] <<<< 69 82";
        let records = parse(output);
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].application.as_deref(), Some("F001020304"));
        assert_eq!(records[0].sfi, 2);
        assert_eq!(records[0].record, 1);
        assert_eq!(records[0].tags[1].tag, "5F24");
        assert_eq!(records[1].status.as_deref(), Some("6982"));
        assert!(records[1].tags.is_empty());
    }
    #[test]
    fn missing_and_malformed_responses_are_not_refusals() {
        let records = parse("[+] >>>> 00 B2 01 0C 00\n[+] >>>> 00 B2 02 0C 00\n[+] <<<< XX\n[+] >>>> 00 B2 03 0C 00\n[+] <<<< 70 FF 90 00");
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].status, None);
        assert_eq!(records[1].status, None);
        assert!(records[2].parse_error.is_some());
    }
    #[test]
    fn no_container_or_unknown_tag_leaks_sensitive_bytes() {
        let tags = decode_tags(
            &[
                0x70, 0x13, 0x5a, 8, 0x12, 0x34, 0x56, 0x78, 0x90, 0x12, 0x34, 0x56, 0x57, 3, 0xde,
                0xad, 0xbe, 0xdf, 1, 1, 0xff,
            ],
            0,
        )
        .unwrap();
        let json = serde_json::to_string(&tags).unwrap();
        assert!(json.contains("1234567890123456"));
        for secret in ["DEADBE", "FF"] {
            assert!(!json.contains(secret));
        }
    }
    #[test]
    fn ignores_non_record_apdus() {
        assert!(parse("[+] >>>> 80 A8 00 00 02 83 00 00\n[+] <<<< 80 02 00 00 90 00").is_empty());
    }
}
