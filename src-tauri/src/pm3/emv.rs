//! Read-only contactless application discovery. No GPO or transaction commands.
use std::collections::HashMap;

use super::output_parser::strip_ansi;
use crate::cards::types::CardData;

pub const PPSE_COMMAND: &str = "emv pse -sa2";

#[derive(Debug, PartialEq)]
pub struct Application {
    pub aid: String,
    pub label: Option<String>,
    pub priority: Option<u8>,
    pub confirmation_required: bool,
}

/// Decode the SELECT response logged by Iceman's `-a` option, including SW1/SW2.
/// A successful APDU alone is insufficient: require a PPSE directory and AIDs.
pub fn parse_ppse(output: &str) -> Result<Vec<Application>, String> {
    let clean = strip_ansi(output);
    let line = clean
        .lines()
        .rev()
        .find_map(|line| line.split_once("<<<< ").map(|(_, hex)| hex))
        .ok_or("No PPSE response received")?;
    let mut bytes = Vec::new();
    for token in line.split_whitespace() {
        if token.len() != 2 {
            return Err("Malformed APDU response".into());
        }
        bytes.push(u8::from_str_radix(token, 16).map_err(|_| "Malformed APDU response")?);
    }
    if bytes.len() < 2 {
        return Err("Truncated PPSE response".into());
    }
    let status = &bytes[bytes.len() - 2..];
    if status != [0x90, 0x00] {
        return Err(format!(
            "PPSE selection returned {:02X}{:02X}",
            status[0], status[1]
        ));
    }
    let root = tlvs(&bytes[..bytes.len() - 2])?;
    let fci = tlvs(field(&root, 0x6f).ok_or("Missing PPSE FCI")?)?;
    if field(&fci, 0x84) != Some(b"2PAY.SYS.DDF01".as_slice()) {
        return Err("Response is not the contactless payment directory".into());
    }
    let proprietary = tlvs(field(&fci, 0xa5).ok_or("Missing PPSE applications")?)?;
    let directory = tlvs(field(&proprietary, 0xbf0c).ok_or("Missing PPSE applications")?)?;
    let mut apps = Vec::new();
    for (_, value) in directory.iter().filter(|(tag, _)| *tag == 0x61) {
        let entry = tlvs(value)?;
        let aid = field(&entry, 0x4f).ok_or("Application has no AID")?;
        if !(5..=16).contains(&aid.len()) {
            return Err("Invalid AID length".into());
        }
        let label = field(&entry, 0x50).map(|bytes| {
            bytes
                .iter()
                .map(|&b| {
                    if (0x20..=0x7e).contains(&b) {
                        b as char
                    } else {
                        '\u{fffd}'
                    }
                })
                .collect()
        });
        let priority_byte = match field(&entry, 0x87) {
            Some([value]) => Some(*value),
            None => None,
            _ => return Err("Invalid application priority".into()),
        };
        apps.push(Application {
            aid: aid.iter().map(|b| format!("{b:02X}")).collect(),
            label,
            priority: priority_byte.map(|v| v & 0x0f).filter(|v| *v != 0),
            confirmation_required: priority_byte.is_some_and(|v| v & 0x80 != 0),
        });
    }
    if apps.is_empty() {
        return Err("PPSE contains no applications".into());
    }
    Ok(apps)
}

pub fn card_data(mut radio: CardData, applications: &[Application]) -> CardData {
    let mut decoded = HashMap::from([
        ("type".into(), "EMV".into()),
        ("applications".into(), applications.len().to_string()),
    ]);
    for key in ["atqa", "sak", "ats"] {
        if let Some(value) = radio.decoded.remove(key) {
            decoded.insert(key.into(), value);
        }
    }
    for (index, app) in applications.iter().enumerate() {
        let priority = app
            .priority
            .map(|p| p.to_string())
            .unwrap_or_else(|| "not specified".into());
        decoded.insert(
            format!("application_{}", index + 1),
            format!(
                "{} | AID {} | Priority {}{}",
                app.label.as_deref().unwrap_or("Unnamed application"),
                app.aid,
                priority,
                if app.confirmation_required {
                    " | Selection confirmation required"
                } else {
                    ""
                }
            ),
        );
    }
    CardData {
        uid: radio.uid,
        raw: String::new(),
        decoded,
    }
}

fn field<'a>(fields: &[(u32, &'a [u8])], tag: u32) -> Option<&'a [u8]> {
    fields
        .iter()
        .find(|(t, _)| *t == tag)
        .map(|(_, value)| *value)
}

/// Bounded BER-TLV decoder. Only definite lengths and at most three tag bytes.
pub(super) fn tlvs(mut data: &[u8]) -> Result<Vec<(u32, &[u8])>, String> {
    let mut result = Vec::new();
    while !data.is_empty() {
        let first = data[0];
        data = &data[1..];
        let mut tag = first as u32;
        if first & 0x1f == 0x1f {
            let mut finished = false;
            for _ in 0..2 {
                let (&byte, rest) = data.split_first().ok_or("Truncated TLV tag")?;
                data = rest;
                tag = (tag << 8) | byte as u32;
                if byte & 0x80 == 0 {
                    finished = true;
                    break;
                }
            }
            if !finished {
                return Err("Unsupported TLV tag length".into());
            }
        }
        let (&length, rest) = data.split_first().ok_or("Missing TLV length")?;
        data = rest;
        let length = if length & 0x80 == 0 {
            length as usize
        } else {
            let count = (length & 0x7f) as usize;
            if count == 0 || count > 2 || data.len() < count {
                return Err("Invalid TLV length".into());
            }
            let value = data[..count]
                .iter()
                .fold(0usize, |n, &b| (n << 8) | b as usize);
            data = &data[count..];
            value
        };
        if length > data.len() {
            return Err("Truncated TLV value".into());
        }
        result.push((tag, &data[..length]));
        data = &data[length..];
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tlv(tag: &[u8], value: &[u8]) -> Vec<u8> {
        let mut out = tag.to_vec();
        if value.len() < 128 {
            out.push(value.len() as u8);
        } else {
            out.extend([0x81, value.len() as u8]);
        }
        out.extend(value);
        out
    }
    fn fixture(directory: &[u8], name: &[u8]) -> String {
        let mut fci = tlv(&[0x84], name);
        fci.extend(tlv(&[0xa5], &tlv(&[0xbf, 0x0c], directory)));
        let mut response = tlv(&[0x6f], &fci);
        response.extend([0x90, 0]);
        format!(
            "[+] <<<< {}",
            response
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(" ")
        )
    }
    fn application(priority: u8) -> Vec<u8> {
        let mut entry = tlv(&[0x4f], &[0xf0, 0x11, 0x22, 0x33, 0x44]);
        entry.extend(tlv(&[0x50], b"TEST APP"));
        entry.extend(tlv(&[0x87], &[priority]));
        tlv(&[0x61], &entry)
    }
    #[test]
    fn parses_multiple_synthetic_applications_and_priority_bits() {
        let mut entries = application(1);
        entries.extend(application(0x82));
        let apps = parse_ppse(&fixture(&entries, b"2PAY.SYS.DDF01")).unwrap();
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].aid, "F011223344");
        assert_eq!(apps[0].label.as_deref(), Some("TEST APP"));
        assert_eq!(apps[1].priority, Some(2));
        assert!(apps[1].confirmation_required);
    }
    #[test]
    fn rejects_unconfirmed_or_malformed_responses() {
        for value in [
            "",
            "[+] <<<< 6A 82",
            "[+] <<<< 6F FF 90 00",
            "[+] <<<< 6F 80 90 00",
            "[+] <<<< XX 90 00",
        ] {
            assert!(parse_ppse(value).is_err());
        }
        assert!(parse_ppse(&fixture(&application(0), b"OTHER DIRECTORY")).is_err());
        assert!(parse_ppse(&fixture(&[], b"2PAY.SYS.DDF01")).is_err());
    }
    #[test]
    fn supports_long_lengths_and_missing_optional_fields() {
        let entry = tlv(&[0x61], &tlv(&[0x4f], &[0xf0, 1, 2, 3, 4]));
        let entries = entry.repeat(20);
        let apps = parse_ppse(&fixture(&entries, b"2PAY.SYS.DDF01")).unwrap();
        assert_eq!(apps.len(), 20);
        assert_eq!(apps[0].priority, None);
        assert_eq!(apps[0].label, None);
    }
    #[test]
    fn candidate_is_not_a_confirmation_and_classic_is_not_probed() {
        use super::super::output_parser::parse_emv_candidate;
        let generic = "[+] UID: 01 02 03 04\n[+] SAK: 20\n[+] Valid ISO 14443-A tag found";
        assert!(parse_emv_candidate(generic).is_some());
        assert!(parse_emv_candidate(&generic.replace("SAK: 20", "SAK: 08")).is_none());
        assert!(parse_emv_candidate("[+] Possible types: EMV").is_none());
        assert!(parse_ppse("[+] Possible types: EMV").is_err());
    }

    #[test]
    fn display_retains_only_radio_and_directory_metadata() {
        let radio = CardData {
            uid: "01020304".into(),
            raw: "discard".into(),
            decoded: HashMap::from([
                ("sak".into(), "20".into()),
                ("unrelated".into(), "discard".into()),
            ]),
        };
        let apps = parse_ppse(&fixture(&application(1), b"2PAY.SYS.DDF01")).unwrap();
        let card = card_data(radio, &apps);
        assert_eq!(card.uid, "01020304");
        assert_eq!(card.decoded["type"], "EMV");
        assert_eq!(card.decoded["sak"], "20");
        assert_eq!(card.decoded["applications"], "1");
        assert!(card.raw.is_empty());
        assert!(!card.decoded.contains_key("unrelated"));
    }

    #[test]
    fn emv_is_read_only_in_backend_even_with_incorrect_cloneable_flag() {
        use crate::cards::types::{CardType, Frequency};
        use crate::state::{WizardAction, WizardMachine, WizardState};
        assert!(!CardType::EMV.is_cloneable());
        assert_eq!(CardType::EMV.frequency(), Frequency::HF);
        for action in [
            WizardAction::StartHfProcess,
            WizardAction::ProceedToWrite {
                blank_type: CardType::EMV.recommended_blank(),
            },
        ] {
            let mut machine = WizardMachine::new();
            machine.current = WizardState::CardIdentified {
                frequency: Frequency::HF,
                card_type: CardType::EMV,
                card_data: CardData {
                    uid: String::new(),
                    raw: String::new(),
                    decoded: HashMap::new(),
                },
                cloneable: true,
                recommended_blank: CardType::EMV.recommended_blank(),
            };
            assert!(machine.transition(action).is_err());
            assert!(matches!(
                machine.current,
                WizardState::CardIdentified { .. }
            ));
        }
    }
}
