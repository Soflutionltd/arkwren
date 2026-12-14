#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsKind {
    Macos,
    Windows,
    Linux,
}

pub fn host_os() -> OsKind {
    if cfg!(target_os = "macos") {
        OsKind::Macos
    } else if cfg!(target_os = "windows") {
        OsKind::Windows
    } else {
        OsKind::Linux
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefix {
    None,
    Disk,
    Verbatim,
    Device,
    Unc,
}

/// A path parsed for a chosen operating system, not for the machine running the test.
/// `..` stays visible: it is never normalized into an allowed location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogicalPath {
    pub os: OsKind,
    pub prefix: Prefix,
    pub drive: Option<u8>,
    pub components: Vec<Vec<u8>>,
    pub absolute: bool,
    pub empty: bool,
    pub nul: bool,
    pub control: bool,
    pub parent: bool,
    pub dot: bool,
    pub empty_segment: bool,
    pub ads: bool,
    pub trailing: bool,
    pub reserved_device: bool,
}

impl LogicalPath {
    pub fn lexical_fault(&self) -> bool {
        self.empty
            || self.nul
            || self.control
            || self.parent
            || self.dot
            || self.empty_segment
            || self.ads
            || self.trailing
            || self.reserved_device
            || !self.absolute
            || matches!(self.prefix, Prefix::Verbatim | Prefix::Device | Prefix::Unc)
    }
}

pub fn parse(os: OsKind, raw: &str) -> LogicalPath {
    match os {
        OsKind::Windows => parse_windows(raw),
        OsKind::Macos | OsKind::Linux => parse_unix(os, raw),
    }
}

fn blank(os: OsKind) -> LogicalPath {
    LogicalPath {
        os,
        prefix: Prefix::None,
        drive: None,
        components: Vec::new(),
        absolute: false,
        empty: false,
        nul: false,
        control: false,
        parent: false,
        dot: false,
        empty_segment: false,
        ads: false,
        trailing: false,
        reserved_device: false,
    }
}

fn mark_text_faults(path: &mut LogicalPath, raw: &str) {
    if raw.is_empty() {
        path.empty = true;
    }
    if raw.as_bytes().contains(&0) {
        path.nul = true;
    }
    if raw.chars().any(forbidden_text) {
        path.control = true;
    }
}

fn push_segment(path: &mut LogicalPath, segment: &str) {
    if segment.is_empty() {
        path.empty_segment = true;
        return;
    }
    if segment == "." {
        path.dot = true;
        return;
    }
    if segment == ".." {
        path.parent = true;
        path.components.push(segment.as_bytes().to_vec());
        return;
    }
    if path.os == OsKind::Windows {
        if segment.contains(':') {
            path.ads = true;
        }
        if segment.ends_with('.') || segment.ends_with(' ') {
            path.trailing = true;
        }
        if is_reserved_device(segment) {
            path.reserved_device = true;
        }
    }
    path.components.push(segment.as_bytes().to_vec());
}

fn parse_unix(os: OsKind, raw: &str) -> LogicalPath {
    let mut path = blank(os);
    mark_text_faults(&mut path, raw);
    if raw.is_empty() {
        return path;
    }
    path.absolute = raw.starts_with('/');
    if raw.contains("//") {
        path.empty_segment = true;
    }
    let mut body = raw;
    if path.absolute {
        body = raw.trim_start_matches('/');
    }
    if body.ends_with('/') {
        path.empty_segment = true;
        body = body.trim_end_matches('/');
    }
    if !body.is_empty() {
        for segment in body.split('/') {
            push_segment(&mut path, segment);
        }
    }
    path
}

fn parse_windows(raw: &str) -> LogicalPath {
    let mut path = blank(OsKind::Windows);
    mark_text_faults(&mut path, raw);
    if raw.is_empty() {
        return path;
    }
    if starts_with_ignore_sep(raw, r"\\?\") || starts_with_ignore_sep(raw, "//?/") {
        path.prefix = Prefix::Verbatim;
        path.absolute = true;
        return path;
    }
    if starts_with_ignore_sep(raw, r"\\.\") || starts_with_ignore_sep(raw, "//./") {
        path.prefix = Prefix::Device;
        path.absolute = true;
        return path;
    }
    if raw.starts_with(r"\\") || raw.starts_with("//") {
        path.prefix = Prefix::Unc;
        path.absolute = true;
        return path;
    }
    let bytes = raw.as_bytes();
    let mut rest = raw;
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        path.prefix = Prefix::Disk;
        path.drive = Some(bytes[0].to_ascii_lowercase());
        rest = &raw[2..];
        if rest.is_empty() || !is_separator(rest.as_bytes()[0]) {
            path.absolute = false;
            path.components.push(b"drive-relative".to_vec());
            return path;
        }
        path.absolute = true;
        rest = rest.trim_start_matches(['\\', '/']);
    }
    if rest.contains("\\\\") || rest.contains("//") {
        path.empty_segment = true;
    }
    if rest.ends_with('\\') || rest.ends_with('/') {
        path.empty_segment = true;
        rest = rest.trim_end_matches(['\\', '/']);
    }
    if !rest.is_empty() {
        for segment in rest.split(['\\', '/']) {
            push_segment(&mut path, segment);
        }
    }
    path
}

fn forbidden_text(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{2029}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
        )
}

fn is_separator(byte: u8) -> bool {
    byte == b'\\' || byte == b'/'
}

fn starts_with_ignore_sep(raw: &str, pattern: &str) -> bool {
    let raw_bytes = raw.as_bytes();
    let pattern_bytes = pattern.as_bytes();
    if raw_bytes.len() < pattern_bytes.len() {
        return false;
    }
    raw_bytes
        .iter()
        .zip(pattern_bytes)
        .all(|(left, right)| normalize_sep(*left) == normalize_sep(*right))
}

fn normalize_sep(byte: u8) -> u8 {
    if byte == b'/' { b'\\' } else { byte }
}

fn is_reserved_device(segment: &str) -> bool {
    let stem = match segment.split('.').next() {
        Some(stem) => stem,
        None => return false,
    };
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Two names that the file system treats as the same entry.
/// macOS (APFS, default) ignores case and Unicode normalization: `données`
/// written precomposed or decomposed is one file. NTFS ignores case beyond
/// ASCII but keeps the normalization. Linux compares bytes.
pub fn same_component(os: OsKind, left: &[u8], right: &[u8]) -> bool {
    if os != OsKind::Linux && left.is_ascii() && right.is_ascii() {
        return left.eq_ignore_ascii_case(right);
    }
    match os {
        OsKind::Linux => left == right,
        OsKind::Macos => folded(left, true) == folded(right, true),
        OsKind::Windows => folded(left, false) == folded(right, false),
    }
}

/// For lists that only ever keep files (exclusions): any spelling the person
/// may have meant counts. Matching too much keeps a file; matching too little
/// would remove one the person protected.
pub fn same_component_loose(left: &[u8], right: &[u8]) -> bool {
    if left.is_ascii() && right.is_ascii() {
        return left.eq_ignore_ascii_case(right);
    }
    folded(left, true) == folded(right, true)
}

fn folded(name: &[u8], normalize: bool) -> std::borrow::Cow<'_, [u8]> {
    use std::borrow::Cow;
    if name.is_ascii() {
        if name.iter().any(u8::is_ascii_uppercase) {
            return Cow::Owned(name.to_ascii_lowercase());
        }
        return Cow::Borrowed(name);
    }
    let Ok(text) = std::str::from_utf8(name) else {
        // Not text: only an identical byte sequence names the same entry.
        return Cow::Owned(name.to_ascii_lowercase());
    };
    let composed = if normalize {
        icu_normalizer::ComposingNormalizerBorrowed::new_nfc().normalize(text)
    } else {
        Cow::Borrowed(text)
    };
    Cow::Owned(composed.to_lowercase().into_bytes())
}

pub fn starts_with(os: OsKind, path: &[Vec<u8>], prefix: &[Vec<u8>]) -> bool {
    path.len() >= prefix.len()
        && path
            .iter()
            .zip(prefix)
            .all(|(left, right)| same_component(os, left, right))
}

pub fn same_path(left: &LogicalPath, right: &LogicalPath) -> bool {
    left.os == right.os
        && left.absolute == right.absolute
        && left.drive == right.drive
        && left.prefix == right.prefix
        && left.components.len() == right.components.len()
        && left
            .components
            .iter()
            .zip(&right.components)
            .all(|(left_part, right_part)| same_component(left.os, left_part, right_part))
}

pub fn strictly_inside(root: &LogicalPath, path: &LogicalPath) -> bool {
    path.components.len() > root.components.len()
        && path.drive == root.drive
        && path.prefix == root.prefix
        && starts_with(path.os, &path.components, &root.components)
}

/// `strictly_inside` or equal, with `same_component_loose`.
pub fn covered_loosely(root: &LogicalPath, path: &LogicalPath) -> bool {
    path.components.len() >= root.components.len()
        && path.drive == root.drive
        && path.prefix == root.prefix
        && path
            .components
            .iter()
            .zip(&root.components)
            .all(|(left, right)| same_component_loose(left, right))
}
