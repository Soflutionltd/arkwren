use std::collections::BTreeMap;

use crate::safety::logical::{OsKind, parse};
use crate::safety::policy::scope_can_grant;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvMap {
    values: BTreeMap<String, String>,
}

impl EnvMap {
    pub fn new() -> Self {
        Self {
            values: BTreeMap::new(),
        }
    }

    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        self.values.insert(key.to_string(), value.into());
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    pub fn from_pairs(pairs: &[(&str, &str)]) -> Self {
        let mut map = Self::new();
        for (key, value) in pairs {
            map.set(key, *value);
        }
        map
    }
}

impl Default for EnvMap {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpandError {
    UnknownVariable(String),
    MissingVariable(String),
    EmptyVariable(String),
    VariableNotAtStart,
    ExtraVariable,
    AbsoluteLiteral,
    NeedsChild,
    UnsafeRoot(String),
    UngrantableScope,
}

impl std::fmt::Display for ExpandError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownVariable(name) => write!(formatter, "unknown variable {name}"),
            Self::MissingVariable(name) => write!(formatter, "missing variable {name}"),
            Self::EmptyVariable(name) => write!(formatter, "empty variable {name}"),
            Self::VariableNotAtStart => write!(formatter, "variable is not the first component"),
            Self::ExtraVariable => write!(formatter, "more than one variable"),
            Self::AbsoluteLiteral => {
                write!(formatter, "absolute path is not a controlled variable")
            }
            Self::NeedsChild => write!(formatter, "scope must name a child of the variable"),
            Self::UnsafeRoot(name) => {
                write!(formatter, "variable {name} is not a usable absolute path")
            }
            Self::UngrantableScope => write!(formatter, "expanded scope is denied or sensitive"),
        }
    }
}

/// Builds the variable map the cleaner is allowed to read.
/// An empty or missing `XDG_*` value is kept as-is: it is not replaced with
/// `$HOME/.config` or `$HOME/.cache`. On macOS, `LIBRARY`, `CACHES` and
/// `APP_SUPPORT` are composed from a usable `HOME` only when they are absent,
/// because those names are not process environment variables.
pub fn user_environment(os: OsKind, raw: &EnvMap) -> EnvMap {
    let mut out = EnvMap::new();
    for key in KNOWN {
        if let Some(value) = raw.get(key) {
            out.set(key, value);
        }
    }
    if os == OsKind::Macos {
        let home = out
            .get("HOME")
            .filter(|home| usable_root(os, home))
            .map(ToOwned::to_owned);
        if let Some(home) = home {
            let home = home.trim_end_matches('/');
            derive(&mut out, "LIBRARY", &format!("{home}/Library"));
            derive(&mut out, "CACHES", &format!("{home}/Library/Caches"));
            derive(
                &mut out,
                "APP_SUPPORT",
                &format!("{home}/Library/Application Support"),
            );
        }
    }
    out
}

/// A rule root is either `${VAR}/child/...` or a bare `${VAR}` other than `HOME`.
/// `HOME` alone would make the whole profile a cleaning scope.
pub fn rule_root_template(template: &str) -> Result<(), ExpandError> {
    if let Some(name) = bare_variable(template) {
        if !KNOWN.contains(&name) {
            return Err(ExpandError::UnknownVariable(name.to_string()));
        }
        if name == "HOME" {
            return Err(ExpandError::UngrantableScope);
        }
        return Ok(());
    }
    let (name, _) = split_template(template)?;
    if !KNOWN.contains(&name) {
        return Err(ExpandError::UnknownVariable(name.to_string()));
    }
    Ok(())
}

fn bare_variable(template: &str) -> Option<&str> {
    let rest = template.strip_prefix("${")?;
    let name = rest.strip_suffix('}')?;
    if valid_name(name) { Some(name) } else { None }
}

pub fn expand_scope(template: &str, env: &EnvMap, os: OsKind) -> Result<String, ExpandError> {
    let (name, segments) = split_template(template)?;
    let root = lookup(env, name)?;
    if !usable_root(os, root) {
        return Err(ExpandError::UnsafeRoot(name.to_string()));
    }
    let joined = join(os, root, &segments);
    let path = parse(os, &joined);
    let home = home_path(env, os);
    if path.lexical_fault() || !scope_can_grant(&path, &home) {
        return Err(ExpandError::UngrantableScope);
    }
    Ok(joined)
}

const KNOWN: &[&str] = &[
    "HOME",
    "XDG_CONFIG_HOME",
    "XDG_CACHE_HOME",
    "XDG_DATA_HOME",
    "LOCALAPPDATA",
    "APPDATA",
    "TEMP",
    "TMPDIR",
    "WINDIR",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES_X86",
    "LIBRARY",
    "CACHES",
    "APP_SUPPORT",
    "CONFIG",
    "CACHE",
    "LOCAL_SHARE",
];

fn derive(map: &mut EnvMap, key: &str, value: &str) {
    if map.get(key).is_none() {
        map.set(key, value);
    }
}

fn alias(name: &str) -> Option<&'static str> {
    match name {
        "CACHE" => Some("XDG_CACHE_HOME"),
        "CONFIG" => Some("XDG_CONFIG_HOME"),
        "LOCAL_SHARE" => Some("XDG_DATA_HOME"),
        _ => None,
    }
}

fn lookup<'a>(env: &'a EnvMap, name: &str) -> Result<&'a str, ExpandError> {
    if !KNOWN.contains(&name) {
        return Err(ExpandError::UnknownVariable(name.to_string()));
    }
    if let Some(value) = env.get(name) {
        if value.is_empty() {
            return Err(ExpandError::EmptyVariable(name.to_string()));
        }
        return Ok(value);
    }
    if let Some(canonical) = alias(name)
        && let Some(value) = env.get(canonical)
    {
        if value.is_empty() {
            return Err(ExpandError::EmptyVariable(name.to_string()));
        }
        return Ok(value);
    }
    Err(ExpandError::MissingVariable(name.to_string()))
}

fn split_template(template: &str) -> Result<(&str, Vec<&str>), ExpandError> {
    if template.is_empty() {
        return Err(ExpandError::NeedsChild);
    }
    if template.starts_with('/') || windows_drive(template) {
        return Err(ExpandError::AbsoluteLiteral);
    }
    let Some(rest_start) = template.strip_prefix("${") else {
        return Err(ExpandError::VariableNotAtStart);
    };
    let Some(end) = rest_start.find('}') else {
        return Err(ExpandError::VariableNotAtStart);
    };
    let name = &rest_start[..end];
    if !valid_name(name) {
        return Err(ExpandError::UnknownVariable(name.to_string()));
    }
    let rest = &rest_start[end + 1..];
    if rest.is_empty() {
        return Err(ExpandError::NeedsChild);
    }
    if !rest.starts_with('/') {
        return Err(ExpandError::VariableNotAtStart);
    }
    if rest.contains('$') {
        return Err(ExpandError::ExtraVariable);
    }
    let mut segments = Vec::new();
    for segment in rest.trim_start_matches('/').split('/') {
        if !valid_segment(segment) {
            return Err(ExpandError::UngrantableScope);
        }
        segments.push(segment);
    }
    if segments.is_empty() {
        return Err(ExpandError::NeedsChild);
    }
    Ok((name, segments))
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_uppercase() => {}
        _ => return false,
    }
    chars.all(|character| {
        character.is_ascii_uppercase() || character.is_ascii_digit() || character == '_'
    })
}

fn valid_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && !segment.contains('\\')
        && !segment.contains(':')
        && !segment.contains('\0')
        && !segment.chars().any(|character| character.is_control())
}

fn windows_drive(template: &str) -> bool {
    let bytes = template.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn usable_root(os: OsKind, value: &str) -> bool {
    let path = parse(os, value);
    path.absolute && !path.lexical_fault() && !path.components.is_empty()
}

fn home_path(env: &EnvMap, os: OsKind) -> crate::safety::logical::LogicalPath {
    match env.get("HOME").filter(|home| usable_root(os, home)) {
        Some(home) => parse(os, home),
        None => parse(os, ""),
    }
}

fn join(os: OsKind, root: &str, segments: &[&str]) -> String {
    let root = root.trim_end_matches(['/', '\\']);
    match os {
        OsKind::Windows => format!("{root}\\{}", segments.join("\\")),
        OsKind::Macos | OsKind::Linux => format!("{root}/{}", segments.join("/")),
    }
}
