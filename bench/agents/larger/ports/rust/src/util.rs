//! Small helpers: amounts, ids, redaction, diagnostics.

const REDACTED: &str = "[redacted]";
const MAX_ID_LENGTH: usize = 32;

/// Sum of two amounts; `None` stands for a sum that does not fit (sticky).
pub fn add_checked(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    a?.checked_add(b?)
}

/// Cents as a decimal string with two decimals, e.g. 1205 -> "12.05".
pub fn format_amount(cents: Option<i64>) -> String {
    match cents {
        Some(cents) => format!("{}.{:02}", cents / 100, cents % 100),
        None => "overflow".to_string(),
    }
}

pub fn valid_id(text: &str) -> bool {
    (1..=MAX_ID_LENGTH).contains(&text.len())
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Replace every occurrence of every non-empty secret in text.
pub fn redact(text: &str, secrets: &[&str]) -> String {
    let mut text = text.to_string();
    for secret in secrets {
        if !secret.is_empty() {
            text = text.replace(secret, REDACTED);
        }
    }
    text
}

pub fn warn(message: &str) {
    eprintln!("ordq: {}", message);
}

pub fn say(message: &str) {
    println!("{}", message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_amounts() {
        assert_eq!(format_amount(Some(0)), "0.00");
        assert_eq!(format_amount(Some(5)), "0.05");
        assert_eq!(format_amount(Some(1205)), "12.05");
        assert_eq!(format_amount(None), "overflow");
    }

    #[test]
    fn adds_checked() {
        assert_eq!(add_checked(Some(2), Some(3)), Some(5));
        assert_eq!(add_checked(Some(i64::MAX), Some(0)), Some(i64::MAX));
        assert_eq!(add_checked(Some(i64::MAX), Some(1)), None);
        assert_eq!(add_checked(None, Some(1)), None);
    }

    #[test]
    fn validates_ids() {
        assert!(valid_id("A-1"));
        assert!(!valid_id(""));
        assert!(!valid_id("a b"));
        assert!(!valid_id(&"x".repeat(33)));
    }

    #[test]
    fn redacts_secrets() {
        assert_eq!(redact("key=abc!", &["abc"]), "key=[redacted]!");
        assert_eq!(redact("nothing", &[""]), "nothing");
    }
}
