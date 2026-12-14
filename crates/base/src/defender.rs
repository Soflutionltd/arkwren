//! A second opinion from Microsoft Defender on one file, on Windows. The
//! scan is a custom scan with `-DisableRemediation`: Defender reports and
//! does nothing to the file. Its exit code 2 means a threat or a scan error,
//! and the two are not told apart: it is shown as such, never as a certain
//! detection.

use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefenderOpinion {
    /// Exit code 0: no malware found.
    NoThreat,
    /// Exit code 2: malware found, or the scan failed. Defender's own words
    /// come with it.
    ThreatOrError(String),
    /// Defender could not be asked: not Windows, not installed, timed out,
    /// or another exit code. Not a clean verdict.
    Unavailable(String),
}

const LIMIT: Duration = Duration::from_secs(300);
const OUTPUT_LIMIT: usize = 64 * 1024;

/// Read Defender's answer from its exit code and output.
pub(crate) fn opinion_from(code: Option<i32>, output: &str) -> DefenderOpinion {
    match code {
        Some(0) => DefenderOpinion::NoThreat,
        Some(2) => DefenderOpinion::ThreatOrError(output.trim().to_string()),
        Some(other) => DefenderOpinion::Unavailable(format!("exit code {other}")),
        None => DefenderOpinion::Unavailable("stopped without an exit code".to_string()),
    }
}

/// Ask Defender about `path`, which must be a full path to a file.
pub fn defender_opinion(path: &Path) -> DefenderOpinion {
    if !path.is_absolute() {
        return DefenderOpinion::Unavailable("not a full path".to_string());
    }
    if !cfg!(windows) {
        return DefenderOpinion::Unavailable("Windows only".to_string());
    }
    if !Path::new(crate::command::DEFENDER).is_file() {
        return DefenderOpinion::Unavailable("Defender is not installed".to_string());
    }
    let Some(file) = path.to_str() else {
        return DefenderOpinion::Unavailable("the path is not valid text".to_string());
    };
    match crate::command::run(
        crate::command::DEFENDER,
        &[
            "-Scan",
            "-ScanType",
            "3",
            "-File",
            file,
            "-DisableRemediation",
        ],
        LIMIT,
        OUTPUT_LIMIT,
    ) {
        Ok(ran) => opinion_from(ran.code, &String::from_utf8_lossy(&ran.stdout)),
        Err(error) => DefenderOpinion::Unavailable(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_code_zero_is_clean_and_two_is_never_a_certain_detection() {
        assert_eq!(opinion_from(Some(0), ""), DefenderOpinion::NoThreat);
        assert_eq!(
            opinion_from(Some(2), " Threat found \n"),
            DefenderOpinion::ThreatOrError("Threat found".to_string())
        );
        assert!(matches!(
            opinion_from(Some(1), ""),
            DefenderOpinion::Unavailable(_)
        ));
        assert!(matches!(
            opinion_from(None, ""),
            DefenderOpinion::Unavailable(_)
        ));
        assert!(matches!(
            defender_opinion(Path::new("relative.exe")),
            DefenderOpinion::Unavailable(_)
        ));
    }
}
