use crate::cards::types::{CardData, CardType, RecoveryAction};
use crate::error::AppError;
use crate::pm3::output_parser::strip_ansi;
use crate::state::WizardAction;

pub(super) type SearchParser = fn(&str) -> Option<(CardType, CardData)>;

pub(super) enum SearchOutcome {
    Supported(CardType, CardData),
    Unsupported,
    Absent,
    Failed(String),
}

pub(super) fn classify(result: Result<String, AppError>, parser: SearchParser) -> SearchOutcome {
    let output = match result {
        Ok(output) => output,
        Err(error) => return SearchOutcome::Failed(error.to_string()),
    };
    if let Some((card_type, data)) = parser(&output) {
        return SearchOutcome::Supported(card_type, data);
    }
    let clean = strip_ansi(&output);
    // LF reports "Valid ... ID found!"; HF reports "Valid ... tag found".
    let detected = clean.lines().any(|line| {
        let line = line.trim();
        line.starts_with("[+] Valid ")
            && (line.contains(" ID found") || line.contains(" tag found"))
    });
    if detected {
        SearchOutcome::Unsupported
    } else if clean.to_lowercase().contains("time out") || clean.to_lowercase().contains("timeout")
    {
        SearchOutcome::Failed(clean)
    } else {
        SearchOutcome::Absent
    }
}

/// Called only after both searches failed to produce a supported card.
/// Positive detection survives an absent/failed search on the other frequency.
pub(super) fn failure_action(outcomes: &[SearchOutcome]) -> WizardAction {
    let (message, user_message, recovery_action) = if outcomes
        .iter()
        .any(|outcome| matches!(outcome, SearchOutcome::Unsupported))
    {
        (
            "Unsupported card detected".to_string(),
            "Card detected, but its type is not supported by Phosphor. See the terminal output for identification details.",
            RecoveryAction::Retry,
        )
    } else if let Some(error) = outcomes.iter().find_map(|outcome| match outcome {
        SearchOutcome::Failed(error) => Some(error),
        _ => None,
    }) {
        (
            error.clone(),
            "Scan incomplete. A search failed or timed out. Check the device connection and terminal output.",
            RecoveryAction::Reconnect,
        )
    } else {
        (
            "No card detected".to_string(),
            "No card found. Place the card on the reader and try again.",
            RecoveryAction::Retry,
        )
    };
    WizardAction::ReportError {
        message,
        user_message: user_message.to_string(),
        recoverable: true,
        recovery_action: Some(recovery_action),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pm3::output_parser::{parse_hf_search, parse_lf_search};

    #[test]
    fn unsupported_detection_works_for_both_frequencies() {
        for (output, parser) in [
            (
                "[+] Valid Paxton ID found!",
                parse_lf_search as SearchParser,
            ),
            (
                "\x1b[32m[+] Valid ISO 14443-A tag found\x1b[0m",
                parse_hf_search,
            ),
        ] {
            assert!(
                matches!(
                    classify(Ok(output.into()), parser),
                    SearchOutcome::Unsupported
                ),
                "output: {} cleaned: {}",
                output,
                strip_ansi(output)
            );
        }
    }

    #[test]
    fn supported_cards_keep_the_existing_parser() {
        let output = "[+] UID: 04 11 22 33 44 55 66\n[+] SAK: 08\n[+] MIFARE Classic 1K\n[+] Valid ISO 14443-A tag found";
        assert!(matches!(
            classify(Ok(output.into()), parse_hf_search),
            SearchOutcome::Supported(..)
        ));
    }

    #[test]
    fn absence_and_timeout_are_distinct() {
        assert!(matches!(
            classify(
                Ok("[-] No known 125/134 kHz tags found".into()),
                parse_lf_search
            ),
            SearchOutcome::Absent
        ));
        assert!(matches!(
            classify(
                Ok("[!] command execution time out\n[-] No data found!".into()),
                parse_lf_search
            ),
            SearchOutcome::Failed(_)
        ));
        assert!(matches!(
            classify(Err(AppError::Timeout("test".into())), parse_hf_search),
            SearchOutcome::Failed(_)
        ));
    }

    fn message(outcomes: &[SearchOutcome]) -> String {
        match failure_action(outcomes) {
            WizardAction::ReportError { message, .. } => message,
            _ => panic!("expected error action"),
        }
    }

    #[test]
    fn positive_detection_survives_other_frequency_failure_or_absence() {
        for other in [SearchOutcome::Absent, SearchOutcome::Failed("test".into())] {
            assert_eq!(
                message(&[SearchOutcome::Unsupported, other]),
                "Unsupported card detected"
            );
        }
        assert_eq!(
            message(&[SearchOutcome::Absent, SearchOutcome::Unsupported]),
            "Unsupported card detected"
        );
    }

    #[test]
    fn partial_failure_is_not_absence() {
        assert_eq!(
            message(&[
                SearchOutcome::Absent,
                SearchOutcome::Failed("timeout".into())
            ]),
            "timeout"
        );
        assert_eq!(
            message(&[
                SearchOutcome::Failed("timeout".into()),
                SearchOutcome::Absent
            ]),
            "timeout"
        );
        assert_eq!(
            message(&[SearchOutcome::Absent, SearchOutcome::Absent]),
            "No card detected"
        );
    }
}
