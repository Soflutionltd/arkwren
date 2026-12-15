//! The desktop's route to the maintenance engine. Only the service can
//! perform administrative work. A preview is consumed by one confirmation.
use base::{MaintenanceError, Places, TaskKind};
use std::path::{Path, PathBuf};

pub enum Error {
    Unavailable,
    Service,
    Close(String),
    Changed,
    Failed,
}
impl From<MaintenanceError> for Error {
    fn from(error: MaintenanceError) -> Self {
        match error {
            MaintenanceError::NotOffered | MaintenanceError::NotFound => Self::Unavailable,
            MaintenanceError::NeedsAdmin => Self::Service,
            MaintenanceError::AppOpen(app) => Self::Close(app),
            _ => Self::Failed,
        }
    }
}

pub enum Report {
    Spotlight(Option<bool>, String),
    Lines(Vec<String>),
    Backup(base::TimeMachineStatus),
    Volume(bool, String),
    Inventory(Vec<String>),
    Compacted(base::CompactReport),
    Completed(String),
}
pub enum Inspection {
    Report(Report),
    Review(Box<Preview>),
}

#[derive(PartialEq, Eq)]
enum Action {
    Database(base::CompactTarget),
    Command(String),
    Admin(String),
}

pub struct Preview {
    id: &'static str,
    home: PathBuf,
    places: Places,
    action: Action,
}
impl Preview {
    pub fn task(&self) -> &'static str {
        self.id
    }
    pub fn detail(&self) -> String {
        match &self.action {
            Action::Database(target) => target.path().display().to_string(),
            Action::Command(cmd) | Action::Admin(cmd) => cmd.clone(),
        }
    }
    pub fn backups(&self) -> Option<PathBuf> {
        matches!(self.action, Action::Database(..))
            .then(|| self.places.data_dir.join("maintenance-backups"))
    }
    pub fn confirm(self) -> Result<Report, Error> {
        let Inspection::Review(current) = inspect(self.id, &self.home, &self.places)? else {
            return Err(Error::Changed);
        };
        if current.action != self.action {
            return Err(Error::Changed);
        }
        if let (Action::Database(target), Some(backups)) = (&self.action, self.backups()) {
            return Ok(Report::Compacted(target.confirm(
                self.id,
                &self.home,
                &apps()?,
                &backups,
            )?));
        }
        let output = match self.action {
            Action::Admin(_) => admin(self.id, &self.places, false)?,
            Action::Command(_) => base::run_quick_maintenance(self.id, &apps()?, false)?,
            _ => return Err(Error::Changed),
        };
        Ok(Report::Completed(output))
    }
}
fn apps() -> Result<base::RunningApps, Error> {
    base::running_apps().map_err(|_| Error::Failed)
}

#[cfg(unix)]
fn admin(task: &str, places: &Places, simulate: bool) -> Result<String, Error> {
    let reply = crate::call(
        &crate::socket_path(places),
        &serde_json::json!({"type":"task","task":task,"simulate":simulate}),
    )
    .map_err(|_| Error::Service)?;
    if reply["type"] != "task-done" || reply["simulated"] != simulate {
        return Err(Error::Service);
    }
    reply["output"]
        .as_str()
        .map(str::to_owned)
        .ok_or(Error::Service)
}
#[cfg(not(unix))]
fn admin(_: &str, _: &Places, _: bool) -> Result<String, Error> {
    Err(Error::Service)
}

pub fn inspect(id: &str, home: &Path, places: &Places) -> Result<Inspection, Error> {
    let os = base::host_os();
    let task = base::maintenance_task(os, id).ok_or(Error::Unavailable)?;
    let failed = |_: String| Error::Failed;
    let report = match task.id {
        "preferences-check" => {
            std::fs::read_dir(home.join("Library/Preferences")).map_err(|_| Error::Unavailable)?;
            Report::Lines(
                base::unreadable_preferences(home)
                    .into_iter()
                    .map(|(p, _)| p.display().to_string())
                    .collect(),
            )
        }
        "login-items-check" => Report::Lines(
            base::broken_login_items(os, Path::new("/"), home)
                .into_iter()
                .map(|p| p.path.display().to_string())
                .collect(),
        ),
        "spotlight-status" => {
            let raw = base::spotlight_status().map_err(failed)?;
            let state = raw
                .lines()
                .find_map(|line| match line.trim().trim_end_matches('.') {
                    "Indexing enabled" => Some(true),
                    "Indexing disabled" => Some(false),
                    _ => None,
                });
            Report::Spotlight(state, raw)
        }
        "time-machine-status" => Report::Backup(base::time_machine_status().map_err(failed)?),
        "verify-disk" => {
            let (ok, log) = base::verify_disk().map_err(failed)?;
            Report::Volume(ok, log)
        }
        // These external tools recompute a deletion set at run time. Only list
        // their suggestions until an exact, pinned selection is possible.
        "homebrew-cleanup" => Report::Inventory(base::homebrew_preview().map_err(failed)?),
        "simulators-unavailable" => Report::Inventory(base::simulators_preview().map_err(failed)?),
        _ if task.kind == TaskKind::Change => {
            let action = if task.needs_admin {
                let cmd = base::admin_maintenance_command(id)?;
                if admin(id, places, true)? != cmd {
                    return Err(Error::Changed);
                }
                Action::Admin(cmd)
            } else if id.starts_with("compact-") {
                let r = base::compact_database(
                    id,
                    home,
                    &apps()?,
                    &places.data_dir.join("maintenance-backups"),
                    true,
                )?;
                Action::Database(base::CompactTarget::capture(&r.database)?)
            } else {
                Action::Command(base::run_quick_maintenance(id, &apps()?, true)?)
            };
            return Ok(Inspection::Review(Box::new(Preview {
                id: task.id,
                home: home.into(),
                places: places.clone(),
                action,
            })));
        }
        _ => return Err(Error::Unavailable),
    };
    Ok(Inspection::Report(report))
}

/// A volume verification can take thirty minutes. Keep it separate from
/// the routine, read-only check, just like every operation that writes.
pub fn routine(task: &base::MaintenanceTask) -> bool {
    task.kind == TaskKind::Report && task.id != "verify-disk"
}

pub struct Diagnostic {
    pub id: &'static str,
    pub result: Result<Report, Error>,
}

pub fn diagnose(home: &Path, places: &Places) -> Vec<Diagnostic> {
    diagnose_until(home, places, &|| false)
}

pub fn diagnose_until(home: &Path, places: &Places, stop: &dyn Fn() -> bool) -> Vec<Diagnostic> {
    base::maintenance_tasks(base::host_os())
        .iter()
        .filter(|task| routine(task))
        .take_while(|_| !stop())
        .map(|task| {
            let result = inspect(task.id, home, places).and_then(|item| match item {
                Inspection::Report(r) => Ok(r),
                Inspection::Review(_) => Err(Error::Unavailable),
            });
            Diagnostic {
                id: task.id,
                result,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_click_never_includes_changes_or_long_disk_verification() {
        for os in [
            base::OsKind::Macos,
            base::OsKind::Linux,
            base::OsKind::Windows,
        ] {
            let tasks = base::maintenance_tasks(os);
            assert!(tasks.iter().any(super::routine));
            for task in tasks.iter().filter(|task| super::routine(task)) {
                assert_eq!(task.kind, base::TaskKind::Report);
                assert!(!task.needs_admin);
                assert_ne!(task.id, "verify-disk");
            }
        }
    }
}
