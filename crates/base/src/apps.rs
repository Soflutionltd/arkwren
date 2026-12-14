//! Which programs are running, to tell whether an app named by a rule is
//! open before its files are touched.

use crate::act::AppState;

/// Linux keeps only the first 15 bytes of a process name (`comm`).
const LINUX_NAME_LIMIT: usize = 15;

/// The names of the processes running when the list was read: the process
/// name and the file name of its executable, both in lower case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningApps {
    names: Vec<String>,
}

/// Read the running processes. An empty list is an error: every system has
/// at least this program running.
pub fn running_apps() -> Result<RunningApps, String> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    let mut system = System::new().map_err(|error| error.to_string())?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    let mut names = Vec::new();
    for process in system.processes().values() {
        names.push(process.name().to_string_lossy().to_lowercase());
        if let Some(file) = process.exe().and_then(|path| path.file_name()) {
            names.push(file.to_string_lossy().to_lowercase());
        }
    }
    RunningApps::from_names(names)
}

impl RunningApps {
    pub fn from_names(names: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut names: Vec<String> = names
            .into_iter()
            .map(|name| name.to_lowercase())
            .filter(|name| !name.is_empty())
            .collect();
        if names.is_empty() {
            return Err("no running process was listed".to_string());
        }
        names.sort_unstable();
        names.dedup();
        Ok(Self { names })
    }

    /// `Running` when a process carries the name, ignoring case. A process
    /// name cut at 15 bytes, as Linux keeps it, counts when the name starts
    /// with it: telling an open app as closed is the mistake to avoid.
    pub fn state(&self, wanted: &str) -> AppState {
        let wanted = wanted.to_lowercase();
        if wanted.is_empty() {
            return AppState::Unknown;
        }
        let found = self.names.iter().any(|name| {
            *name == wanted || (name.len() == LINUX_NAME_LIMIT && wanted.starts_with(name.as_str()))
        });
        if found {
            AppState::Running
        } else {
            AppState::Closed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &[&str]) -> RunningApps {
        RunningApps::from_names(names.iter().map(|name| (*name).to_string())).expect("list")
    }

    #[test]
    fn names_match_without_case_and_cut_linux_names_count() {
        let running = list(&["Google Chrome", "chrome.exe", "telegram-deskto"]);
        assert_eq!(running.state("google chrome"), AppState::Running);
        assert_eq!(running.state("Chrome.EXE"), AppState::Running);
        assert_eq!(running.state("telegram-desktop"), AppState::Running);
        assert_eq!(running.state("Slack"), AppState::Closed);
        assert_eq!(running.state("chrome"), AppState::Closed);
        assert_eq!(running.state(""), AppState::Unknown);
    }

    #[test]
    fn an_empty_list_is_an_error() {
        assert!(RunningApps::from_names(Vec::new()).is_err());
        assert!(RunningApps::from_names(vec![String::new()]).is_err());
    }

    #[test]
    fn this_test_program_is_seen_running() {
        let running = running_apps().expect("process list");
        let own = std::env::current_exe().expect("own path");
        let file = own
            .file_name()
            .expect("file name")
            .to_string_lossy()
            .to_string();
        assert_eq!(running.state(&file), AppState::Running);
        assert_eq!(
            running.state("no-such-program-arkwren-test"),
            AppState::Closed
        );
    }
}
