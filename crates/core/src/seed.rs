use crate::Edition;
use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SeedError {
    #[error("seed is empty")]
    Empty,
    #[error("{0}")]
    OutOfRange(String),
    #[error("seed text is empty")]
    EmptyText,
    #[error("text seeds are not supported for Bedrock Edition yet")]
    TextUnsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeedSource {
    Numeric,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seed {
    bits: u64,
    source: SeedSource,
}

pub fn java_string_hash(text: &str) -> i32 {
    let mut hash: i32 = 0;
    for unit in text.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(unit as i32);
    }
    hash
}

fn is_decimal_integer(text: &str) -> bool {
    let bytes = text.as_bytes();
    let digits = match bytes.first() {
        Some(b'+') | Some(b'-') => &bytes[1..],
        _ => bytes,
    };
    !digits.is_empty() && digits.iter().all(u8::is_ascii_digit)
}

fn text_seed(text: &str) -> Seed {
    let hash = java_string_hash(text);
    Seed {
        bits: hash as i64 as u64,
        source: SeedSource::Text,
    }
}

fn out_of_range(text: &str) -> SeedError {
    let suggestion = text
        .parse::<i128>()
        .ok()
        .filter(|value| *value >= -(u64::MAX as i128) && *value <= u64::MAX as i128)
        .map(|value| (value as u64) as i64);
    match suggestion {
        Some(signed) => SeedError::OutOfRange(format!(
            "integer {text} is outside the signed 64-bit range; its two's-complement signed value is {signed}; use text:{text} to hash it as text"
        )),
        None => SeedError::OutOfRange(format!(
            "integer {text} is outside the signed 64-bit range; use text:{text} to hash it as text"
        )),
    }
}

impl Seed {
    pub const fn from_bits(bits: u64) -> Self {
        Self {
            bits,
            source: SeedSource::Numeric,
        }
    }

    pub const fn from_signed(value: i64) -> Self {
        Self::from_bits(value as u64)
    }

    pub fn parse(edition: Edition, input: &str) -> Result<Self, SeedError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(SeedError::Empty);
        }
        if let Some(text) = trimmed.strip_prefix("text:") {
            if text.is_empty() {
                return Err(SeedError::EmptyText);
            }
            return match edition {
                Edition::Java => Ok(text_seed(text)),
                Edition::Bedrock => Err(SeedError::TextUnsupported),
            };
        }
        if is_decimal_integer(trimmed) {
            return match trimmed.parse::<i64>() {
                Ok(value) => Ok(Self::from_signed(value)),
                Err(_) => Err(out_of_range(trimmed)),
            };
        }
        match edition {
            Edition::Java => Ok(text_seed(trimmed)),
            Edition::Bedrock => Err(SeedError::TextUnsupported),
        }
    }

    pub const fn bits(self) -> u64 {
        self.bits
    }

    pub const fn signed(self) -> i64 {
        self.bits as i64
    }

    pub const fn unsigned(self) -> u64 {
        self.bits
    }

    pub const fn source(self) -> SeedSource {
        self.source
    }

    pub fn is_text(self) -> bool {
        matches!(self.source, SeedSource::Text)
    }
}

impl fmt::Display for Seed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.signed())
    }
}

#[cfg(test)]
mod tests {
    use super::{Seed, SeedError, SeedSource, java_string_hash};
    use crate::Edition;

    #[test]
    fn hashes_text_like_java() {
        assert_eq!(java_string_hash("hello"), 99_162_322);
        assert_eq!(java_string_hash("123"), 48_690);
        assert_eq!(java_string_hash("😀"), 1_772_899);
    }

    #[test]
    fn parses_signed_boundaries() {
        let min = Seed::parse(Edition::Java, "-9223372036854775808").unwrap();
        let max = Seed::parse(Edition::Java, "9223372036854775807").unwrap();
        assert_eq!(min.signed(), i64::MIN);
        assert_eq!(max.signed(), i64::MAX);
        assert_eq!(min.unsigned(), 1u64 << 63);
        assert_eq!(Seed::parse(Edition::Java, " +42 ").unwrap().signed(), 42);
        assert_eq!(Seed::parse(Edition::Java, "-0").unwrap().signed(), 0);
    }

    #[test]
    fn hashes_java_text_seeds() {
        let seed = Seed::parse(Edition::Java, "hello").unwrap();
        assert_eq!(seed.signed(), 99_162_322);
        assert_eq!(seed.source(), SeedSource::Text);
        let emoji = Seed::parse(Edition::Java, "😀").unwrap();
        assert_eq!(emoji.signed(), 1_772_899);
        let forced = Seed::parse(Edition::Java, "text:123").unwrap();
        assert_eq!(forced.signed(), 48_690);
        assert!(forced.is_text());
    }

    #[test]
    fn rejects_unsigned_or_oversized_integers_without_wrapping() {
        let error = Seed::parse(Edition::Java, "18446744073709551615").unwrap_err();
        assert!(matches!(error, SeedError::OutOfRange(_)));
        assert!(error.to_string().contains("signed value is -1"));
        let error = Seed::parse(Edition::Java, "9223372036854775808").unwrap_err();
        assert!(error.to_string().contains("-9223372036854775808"));
        let huge =
            Seed::parse(Edition::Java, "999999999999999999999999999999999999999999").unwrap_err();
        assert!(huge.to_string().contains("text:"));
    }

    #[test]
    fn rejects_bad_text_and_empty_input() {
        assert_eq!(Seed::parse(Edition::Java, "   "), Err(SeedError::Empty));
        assert_eq!(
            Seed::parse(Edition::Java, "text:"),
            Err(SeedError::EmptyText)
        );
        assert_eq!(
            Seed::parse(Edition::Bedrock, "hello"),
            Err(SeedError::TextUnsupported)
        );
        assert_eq!(
            Seed::parse(Edition::Bedrock, "text:123"),
            Err(SeedError::TextUnsupported)
        );
        assert_eq!(Seed::parse(Edition::Bedrock, "-7").unwrap().signed(), -7);
    }
}
