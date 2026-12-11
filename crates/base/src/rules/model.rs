use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub schema_version: u32,
    pub id: String,
    pub revision: u32,
    pub platform: String,
    pub category: String,
    pub risk: String,
    pub preselected: bool,
    pub restorable: bool,
    pub roots: Vec<String>,
    #[serde(rename = "match")]
    pub match_kind: Match,
    pub action: Action,
    pub evidence: Evidence,
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_commit: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires_closed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Match {
    Children {
        min_age_days: u32,
    },
    ChildSubdir {
        path: Vec<String>,
        min_age_days: u32,
    },
    NamedChildren {
        names: Vec<String>,
        min_age_days: u32,
    },
    Files {
        names: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        child_dir_suffix: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        skip_if_child_exists: Vec<String>,
        min_age_days: u32,
    },
    Recursive {
        anchor: String,
        targets: Vec<String>,
        excluded_ancestors: Vec<String>,
        max_depth: u32,
        min_age_days: u32,
    },
    Redist {
        names: Vec<String>,
        min_age_days: u32,
    },
    Hold,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    Trash,
    Native { tool: String },
    Hold,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub status: String,
    pub rationale: String,
    pub references: Vec<String>,
}
