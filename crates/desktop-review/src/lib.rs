use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// A decision applies to these exact prepared MRI, mask, mesh and metadata bytes.
pub fn revision(components: [&[u8]; 4]) -> String {
    let mut hash = hasher();
    hash.update(b"LFCASE\x01\0");
    for component in components {
        hash.update((component.len() as u32).to_le_bytes());
        hash.update(component);
    }
    format!("{:x}", hash.finalize())
}

/// Hash a validated prepared bundle using the same format as its separate components.
pub fn bundle_revision(bytes: &[u8]) -> String {
    let mut hash = hasher();
    hash.update(bytes);
    format!("{:x}", hash.finalize())
}

fn hasher() -> Sha256 {
    let mut hash = Sha256::new();
    hash.update(b"LupaFrame prepared case review v1\0");
    hash
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Appointment {
    pub case_id: String,
    pub date: String,
    pub series: String,
}

impl Appointment {
    pub fn is_complete(&self) -> bool {
        let bytes = self.date.as_bytes();
        let valid_date = bytes.len() == 10
            && bytes.iter().enumerate().all(|(i, &byte)| {
                if i == 4 || i == 7 {
                    byte == b'-'
                } else {
                    byte.is_ascii_digit()
                }
            });
        if !valid_date || !valid_field(&self.case_id) || !valid_field(&self.series) {
            return false;
        }
        let year: u32 = self.date[0..4].parse().unwrap();
        let month: u32 = self.date[5..7].parse().unwrap();
        let day: u32 = self.date[8..10].parse().unwrap();
        let days = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if year.is_multiple_of(4)
                && (!year.is_multiple_of(100) || year.is_multiple_of(400)) =>
            {
                29
            }
            2 => 28,
            _ => 0,
        };
        year > 0 && (1..=days).contains(&day)
    }
}

fn valid_field(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 256
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Side {
    Left,
    Right,
    Midline,
}

impl Side {
    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Midline => "Midline",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Decision {
    Approved { side: Side },
    Rejected,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Record {
    pub appointment: Appointment,
    pub reviewer: String,
    pub decision: Decision,
}

impl Record {
    pub fn is_valid(&self) -> bool {
        self.appointment.is_complete() && valid_field(&self.reviewer)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SavedReview {
    pub case_revision: String,
    pub version: String,
    pub reviewed_at: u64,
    pub record: Record,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ReviewUpdate {
    pub previous_version: Option<String>,
    pub record: Record,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prepared_case_has_the_same_revision_in_both_supported_forms() {
        let components: [&[u8]; 4] = [b"metadata", b"MRI and mask voxels", b"brain", b"finding"];
        let mut bundle = b"LFCASE\x01\0".to_vec();
        for part in components {
            bundle.extend_from_slice(&(part.len() as u32).to_le_bytes());
            bundle.extend_from_slice(part);
        }
        assert_eq!(bundle_revision(&bundle), revision(components));
    }

    #[test]
    fn any_component_change_requires_a_new_review() {
        let components: [&[u8]; 4] = [b"metadata", b"MRI and mask voxels", b"brain", b"finding"];
        let original = revision(components);
        for i in 0..components.len() {
            let mut changed = components;
            changed[i] = b"changed";
            assert_ne!(revision(changed), original);
        }
        assert_ne!(
            revision([b"ab", b"c", b"", b""]),
            revision([b"a", b"bc", b"", b""])
        );
    }

    #[test]
    fn matching_requires_a_calendar_date_and_all_identifiers() {
        let mut chart = Appointment {
            case_id: "TRAINING-VS101".into(),
            date: "2024-02-29".into(),
            series: "1.2.3".into(),
        };
        assert!(chart.is_complete());
        for date in [
            "2025-02-29",
            "2024-9-02",
            "2024-13-01",
            "0000-01-01",
            "2024-04-31",
        ] {
            chart.date = date.into();
            assert!(!chart.is_complete(), "{date}");
        }
        chart.date = "2024-02-29".into();
        chart.series.clear();
        assert!(!chart.is_complete());
    }
}
