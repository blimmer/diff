use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BaseSelection {
    #[default]
    Auto,
    Ref(String),
}

impl BaseSelection {
    #[must_use]
    pub fn pinned(&self) -> Option<&str> {
        match self {
            Self::Auto => None,
            Self::Ref(name) => Some(name),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseCandidate {
    pub name: String,
    pub commits: usize,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub head: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BaseHealth {
    #[default]
    Ok,
    Stale,
    Missing,
}
