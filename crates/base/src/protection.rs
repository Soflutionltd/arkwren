//! Observations only. An installed XProtect bundle does not prove that a scan ran.
use std::{path::Path, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Enabled,
    Disabled,
    Unknown,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Protection {
    pub gatekeeper: State,
    pub firewall: State,
    pub sip: State,
    pub xprotect_version: Option<String>,
}

fn read(program: &str, flag: &str) -> Option<String> {
    let output = crate::command::run(program, &[flag], Duration::from_secs(3), 4096).ok()?;
    if !output.success || output.cut || !output.stderr.is_empty() {
        return None;
    }
    Some(String::from_utf8(output.stdout).ok()?.trim().to_owned())
}

fn interpret(
    gate: Option<&str>,
    firewall: Option<&str>,
    sip: Option<&str>,
    xprotect_version: Option<String>,
) -> Protection {
    use State::*;
    Protection {
        gatekeeper: match gate {
            Some("assessments enabled") => Enabled,
            Some("assessments disabled") => Disabled,
            _ => Unknown,
        },
        firewall: match firewall {
            Some(
                "Firewall is enabled. (State = 1)"
                | "Firewall is enabled. (State = 2)"
                | "Firewall is set to block all non-essential incoming connections. (State = 2)",
            ) => Enabled,
            Some("Firewall is disabled. (State = 0)") => Disabled,
            _ => Unknown,
        },
        sip: match sip {
            Some("System Integrity Protection status: enabled.") => Enabled,
            Some("System Integrity Protection status: disabled.") => Disabled,
            _ => Unknown,
        },
        xprotect_version,
    }
}

fn version(path: &Path) -> Option<String> {
    let info = plist::Value::from_file(path).ok()?;
    let fields = info.as_dictionary()?;
    let version = fields.get("CFBundleVersion")?.as_string()?;
    (!version.is_empty()
        && version.len() <= 48
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())))
    .then(|| version.to_string())
}

pub fn inspect() -> Protection {
    let gate = read("/usr/sbin/spctl", "--status");
    let firewall = read(
        "/usr/libexec/ApplicationFirewall/socketfilterfw",
        "--getglobalstate",
    );
    let sip = read("/usr/bin/csrutil", "status");
    let bundle = [
        "/private/var/protected/xprotect",
        "/Library/Apple/System/Library/CoreServices",
        "/System/Library/CoreServices",
    ]
    .iter()
    .find_map(|dir| version(&Path::new(dir).join("XProtect.bundle/Contents/Info.plist")));
    interpret(gate.as_deref(), firewall.as_deref(), sip.as_deref(), bundle)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_only_unambiguous_observations() {
        let obs = interpret(
            Some("assessments enabled"),
            Some("Firewall is disabled. (State = 0)"),
            Some("System Integrity Protection status: enabled."),
            None,
        );
        assert_eq!(obs.gatekeeper, State::Enabled);
        assert_eq!(obs.firewall, State::Disabled);
        assert_eq!(obs.sip, State::Enabled);
        let other = interpret(
            None,
            Some("unknown (State = 1)"),
            Some("System Integrity Protection status: unknown (Custom Configuration)."),
            None,
        );
        assert_eq!(
            [other.gatekeeper, other.firewall, other.sip],
            [State::Unknown; 3]
        );
        assert_eq!(other.xprotect_version, None);
    }
}
