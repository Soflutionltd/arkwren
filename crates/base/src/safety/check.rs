use crate::safety::logical::{LogicalPath, OsKind, parse, strictly_inside};
use crate::safety::policy::{is_denied, is_sensitive, scope_can_grant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsFacts {
    pub symlink: bool,
    pub ancestor_symlink: bool,
    pub resolved_target: Option<String>,
    pub same_filesystem: bool,
    pub cloud_placeholder: bool,
    pub contains_repository: bool,
}

impl FsFacts {
    /// A normal file already known to sit on the same filesystem as its scope.
    /// Production code must fill this from `inspect_path`, not from this helper.
    pub fn same_disk() -> Self {
        Self {
            symlink: false,
            ancestor_symlink: false,
            resolved_target: None,
            same_filesystem: true,
            cloud_placeholder: false,
            contains_repository: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Empty,
    NotAbsolute,
    Nul,
    ControlChar,
    ParentSegment,
    DotSegment,
    EmptySegment,
    DevicePrefix,
    Unc,
    DriveRelative,
    AlternateDataStream,
    TrailingName,
    ReservedDevice,
    OutsideScope,
    DeniedRoot,
    ForeignProfile,
    Sensitive,
    Symlink,
    UnresolvedLink,
    CrossesFilesystem,
    CloudPlaceholder,
    Excluded,
    Repository,
    NotUtf8,
    Unreadable,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::NotAbsolute => "not-absolute",
            Self::Nul => "nul",
            Self::ControlChar => "control",
            Self::ParentSegment => "parent",
            Self::DotSegment => "dot",
            Self::EmptySegment => "empty-segment",
            Self::DevicePrefix => "device",
            Self::Unc => "unc",
            Self::DriveRelative => "drive-relative",
            Self::AlternateDataStream => "ads",
            Self::TrailingName => "trailing",
            Self::ReservedDevice => "reserved",
            Self::OutsideScope => "outside",
            Self::DeniedRoot => "denied",
            Self::ForeignProfile => "foreign-profile",
            Self::Sensitive => "sensitive",
            Self::Symlink => "symlink",
            Self::UnresolvedLink => "unresolved-link",
            Self::CrossesFilesystem => "cross-filesystem",
            Self::CloudPlaceholder => "cloud",
            Self::Excluded => "excluded",
            Self::Repository => "repository",
            Self::NotUtf8 => "not-utf8",
            Self::Unreadable => "unreadable",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub refusals: Vec<Refusal>,
}

impl Verdict {
    pub fn allowed(&self) -> bool {
        self.refusals.is_empty()
    }

    pub fn contains(&self, refusal: Refusal) -> bool {
        self.refusals.contains(&refusal)
    }
}

pub struct PathReview<'a> {
    pub os: OsKind,
    pub home: &'a str,
    pub scopes: &'a [&'a str],
    pub exclusions: &'a [&'a str],
    pub path: &'a str,
    pub facts: &'a FsFacts,
}

/// A path a restore must refuse even when the receipt's own scope was rewritten.
/// The home is the one the caller passes, never the home stored on the line.
pub(crate) fn protected_place(os: OsKind, home: &str, path: &str) -> bool {
    let path = parse(os, path);
    let home = parse(os, home);
    path.lexical_fault() || is_denied(&path, &home) || is_sensitive(&path, &home)
}

pub fn review_path(input: &PathReview<'_>) -> Verdict {
    review_with(input, Grant::Rule)
}

/// The same checks for a file the person picked inside a folder they chose
/// (a duplicate, a large file). Their own folders may grant, the home
/// included; system places, other profiles and sensitive folders never do,
/// and the path itself goes through every check `review_path` makes.
pub fn review_chosen_path(input: &PathReview<'_>) -> Verdict {
    review_with(input, Grant::Chosen)
}

/// What lets a path be proposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grant {
    /// Under a rule's root.
    Rule,
    /// Inside a folder the person chose.
    Chosen,
    /// One of the few browser history files `trace_file` names, inside a
    /// browser profile, which stays protected for everything else.
    Trace,
    /// An app bundle directly in `/Applications` or `~/Applications`
    /// (macOS), and nothing else there.
    App,
}

/// The checks for `grant`.
pub fn review_with(input: &PathReview<'_>, grant: Grant) -> Verdict {
    let mut refusals = Vec::new();
    let path = parse(input.os, input.path);
    let home = parse(input.os, input.home);
    push_lexical(&path, &mut refusals);
    if is_denied(&path, &home) {
        refusals.push(Refusal::DeniedRoot);
    }
    if crate::safety::policy::is_foreign_profile(&path, &home) {
        refusals.push(Refusal::ForeignProfile);
    }
    // A trace is inside a protected browser profile on purpose: only the
    // exact files `trace_file` names lift that protection, nothing else.
    let named_trace = grant == Grant::Trace && crate::safety::policy::trace_file(&path, &home);
    let app_resource = grant == Grant::Chosen
        && path
            .components
            .iter()
            .any(|name| name.len() > 4 && name[name.len() - 4..].eq_ignore_ascii_case(b".app"));
    if app_resource
        || (grant == Grant::Trace && !named_trace)
        || (!named_trace && is_sensitive(&path, &home))
    {
        refusals.push(Refusal::Sensitive);
    }
    if !path.lexical_fault() && !inside_a_granting_scope(&path, &home, input.scopes, grant) {
        refusals.push(Refusal::OutsideScope);
    }
    if excluded(&path, input.os, input.exclusions) {
        refusals.push(Refusal::Excluded);
    }
    push_facts(input, &mut refusals);
    refusals.sort_by_key(|refusal| refusal.code());
    refusals.dedup();
    Verdict { refusals }
}

fn push_lexical(path: &LogicalPath, refusals: &mut Vec<Refusal>) {
    if path.empty {
        refusals.push(Refusal::Empty);
    }
    if !path.absolute {
        refusals.push(Refusal::NotAbsolute);
    }
    if path.nul {
        refusals.push(Refusal::Nul);
    }
    if path.control {
        refusals.push(Refusal::ControlChar);
    }
    if path.parent {
        refusals.push(Refusal::ParentSegment);
    }
    if path.dot {
        refusals.push(Refusal::DotSegment);
    }
    if path.empty_segment {
        refusals.push(Refusal::EmptySegment);
    }
    if path.ads {
        refusals.push(Refusal::AlternateDataStream);
    }
    if path.trailing {
        refusals.push(Refusal::TrailingName);
    }
    if path.reserved_device {
        refusals.push(Refusal::ReservedDevice);
    }
    match path.prefix {
        crate::safety::logical::Prefix::Verbatim | crate::safety::logical::Prefix::Device => {
            refusals.push(Refusal::DevicePrefix);
        }
        crate::safety::logical::Prefix::Unc => refusals.push(Refusal::Unc),
        crate::safety::logical::Prefix::Disk | crate::safety::logical::Prefix::None => {}
    }
    if path.os == OsKind::Windows
        && path.prefix == crate::safety::logical::Prefix::Disk
        && !path.absolute
    {
        refusals.push(Refusal::DriveRelative);
    }
}

fn inside_a_granting_scope(
    path: &LogicalPath,
    home: &LogicalPath,
    scopes: &[&str],
    grant: Grant,
) -> bool {
    scopes.iter().any(|scope_text| {
        let scope = parse(path.os, scope_text);
        let grants = match grant {
            Grant::Rule => scope_can_grant(&scope, home),
            Grant::Chosen => crate::safety::policy::chosen_scope_can_grant(&scope, home),
            Grant::Trace => {
                scope.absolute && !scope.lexical_fault() && strictly_inside(home, &scope)
            }
            Grant::App => {
                return crate::safety::policy::app_bundle_place(path, &scope, home);
            }
        };
        grants && strictly_inside(&scope, path)
    })
}

/// A path is excluded when it is an exclusion, sits inside one, or holds one:
/// moving a folder moves everything in it.
fn excluded(path: &LogicalPath, os: OsKind, exclusions: &[&str]) -> bool {
    exclusions.iter().any(|exclusion| {
        let excluded_path = parse(os, exclusion);
        !excluded_path.lexical_fault()
            && excluded_path.absolute == path.absolute
            && (crate::safety::logical::covered_loosely(&excluded_path, path)
                || crate::safety::logical::covered_loosely(path, &excluded_path))
    })
}

fn push_facts(input: &PathReview<'_>, refusals: &mut Vec<Refusal>) {
    if input.facts.cloud_placeholder {
        refusals.push(Refusal::CloudPlaceholder);
    }
    if !input.facts.same_filesystem {
        refusals.push(Refusal::CrossesFilesystem);
    }
    if input.facts.contains_repository {
        refusals.push(Refusal::Repository);
    }
    if input.facts.symlink {
        refusals.push(Refusal::Symlink);
    }
    if input.facts.symlink || input.facts.ancestor_symlink {
        match &input.facts.resolved_target {
            Some(target) => {
                let mut replay_facts = FsFacts::same_disk();
                replay_facts.same_filesystem = input.facts.same_filesystem;
                replay_facts.cloud_placeholder = input.facts.cloud_placeholder;
                let replay = review_path(&PathReview {
                    os: input.os,
                    home: input.home,
                    scopes: input.scopes,
                    exclusions: input.exclusions,
                    path: target,
                    facts: &replay_facts,
                });
                refusals.extend(replay.refusals);
            }
            None => refusals.push(Refusal::UnresolvedLink),
        }
    }
}
