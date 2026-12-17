use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edition {
    Java,
    Bedrock,
}

impl Edition {
    pub const ALL: [Edition; 2] = [Edition::Java, Edition::Bedrock];

    pub const fn id(self) -> &'static str {
        match self {
            Edition::Java => "java",
            Edition::Bedrock => "bedrock",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Edition::Java => "Java Edition",
            Edition::Bedrock => "Bedrock Edition",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "java" | "je" => Some(Edition::Java),
            "bedrock" | "be" => Some(Edition::Bedrock),
            _ => None,
        }
    }
}

impl fmt::Display for Edition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

impl FromStr for Edition {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or_else(|| format!("unknown edition: {value}"))
    }
}

#[cfg(test)]
mod tests {
    use super::Edition;

    #[test]
    fn parses_names() {
        assert_eq!(Edition::parse("Java"), Some(Edition::Java));
        assert_eq!(Edition::parse("be"), Some(Edition::Bedrock));
        assert_eq!(Edition::parse("other"), None);
    }
}
