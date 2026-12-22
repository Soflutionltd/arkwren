//! Review an installed app, then separately review files left after removal.
//! Only a successful receipt can start the second step.
use crate::{
    AppState, Candidate, Disposal, EnvMap, ExecuteOptions, FileIdentity, Found, InstalledApp,
    OsKind, PRODUCT, Places, Plan, Presence, ReceiptEntry, Report, RunningApps, Settings,
    app_removal, chosen_plan, execute, file_identity, host_os, installed, leftovers,
    looks_like_bundle_id, measure, read_exclusions, running_apps, spotlight_has,
};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    Settings,
    Protected,
    Incomplete,
    Running,
    Unknown,
    Changed,
    Present,
    Inventory,
    Journal,
}

#[derive(Clone)]
pub struct Session {
    env: EnvMap,
    places: Places,
    settings: Settings,
    home: String,
    folders: Vec<PathBuf>,
    indexed: fn(&str) -> io::Result<bool>,
    running: fn() -> Result<RunningApps, String>,
}

#[derive(Clone)]
pub struct App {
    info: InstalledApp,
    identity: Option<FileIdentity>,
    blocked: Option<Error>,
}

impl App {
    pub fn info(&self) -> &InstalledApp {
        &self.info
    }
    pub fn blocked(&self) -> Option<Error> {
        self.blocked
    }

    /// Allocated space is different from the logical size of a trash plan.
    pub fn allocated(&self, stop: &AtomicBool) -> Option<u64> {
        let path = &self.info.path;
        let identity = self.identity?;
        if file_identity(path).ok()? != identity {
            return None;
        }
        let usage = measure(path, stop, |_| {}).ok()?;
        (usage.unreadable == 0
            && usage.other_devices.is_empty()
            && file_identity(path).ok()? == identity)
            .then_some(usage.allocated)
    }
}

pub struct Inventory {
    pub apps: Vec<App>,
    pub complete: bool,
}

pub struct Remnants {
    session: Session,
    app: App,
    plan: Plan,
    skipped: usize,
}

impl Remnants {
    pub fn items(&self) -> &[Candidate] {
        self.plan.candidates()
    }
    pub fn skipped(&self) -> usize {
        self.skipped
    }
    pub fn name(&self) -> &str {
        &self.app.info.name
    }
    pub fn preview(self, ids: Vec<String>) -> Result<Preview, Error> {
        self.session.prepare(self.app, self.plan, ids, true)
    }
}

pub struct Preview {
    session: Session,
    app: App,
    plan: Plan,
    ids: Vec<String>,
    token: String,
    files: bool,
    rows: Vec<ReceiptEntry>,
}

pub struct Outcome {
    session: Session,
    app: App,
    files: bool,
    report: Report,
}

impl Outcome {
    pub fn entries(&self) -> &[ReceiptEntry] {
        &self.report.entries
    }
    pub fn name(&self) -> &str {
        &self.app.info.name
    }
    pub fn removed(&self) -> bool {
        !self.files
            && matches!(self.entries(), [row] if row.result == "moved" && row.rule == "app.remove")
    }
    pub fn remnants(&self) -> Result<Remnants, Error> {
        if !self.removed() {
            return Err(Error::Changed);
        }
        let found = self.session.remaining(&self.app)?;
        let plan = self.session.plan(&found)?;
        Ok(Remnants {
            app: self.app.clone(),
            session: self.session.clone(),
            skipped: found.len().saturating_sub(plan.candidates().len()),
            plan,
        })
    }
}

impl Session {
    pub fn new(env: &EnvMap, places: &Places, settings: &Settings) -> Result<Self, Error> {
        if host_os() != OsKind::Macos {
            return Err(Error::Unsupported);
        }
        let home = env.get("HOME").ok_or(Error::Settings)?.to_owned();
        Ok(Self {
            env: env.clone(),
            places: places.clone(),
            settings: settings.clone(),
            folders: installed::app_folders(Path::new(&home)).into(),
            home,
            indexed: spotlight_has,
            running: running_apps,
        })
    }

    fn read(&self) -> (Vec<InstalledApp>, bool) {
        let mut complete = true;
        let mut apps = Vec::new();
        for folder in &self.folders {
            match fs::symlink_metadata(folder) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Ok(meta) if meta.is_dir() => {}
                _ => {
                    complete = false;
                    continue;
                }
            }
            match installed::read_apps(folder) {
                Ok((items, all)) => {
                    complete &= all;
                    apps.extend(items);
                }
                Err(_) => complete = false,
            }
        }
        (apps, complete)
    }

    pub fn inventory(&self) -> Inventory {
        let (mut items, complete) = self.read();
        items.sort_by_cached_key(|a| (a.name.to_lowercase(), a.path.clone()));
        let running = (self.running)();
        let apps = items
            .into_iter()
            .map(|info| {
                let identity = file_identity(&info.path).ok();
                let blocked = self.eligible(&info, identity, running.as_ref().ok()).err();
                App {
                    info,
                    identity,
                    blocked,
                }
            })
            .collect();
        Inventory { apps, complete }
    }

    fn eligible(
        &self,
        info: &InstalledApp,
        identity: Option<FileIdentity>,
        running: Option<&RunningApps>,
    ) -> Result<(), Error> {
        if info.apple
            || info.name.eq_ignore_ascii_case(PRODUCT.name)
            || info
                .bundle_id
                .as_deref()
                .is_some_and(|id| id.eq_ignore_ascii_case(PRODUCT.identifier))
        {
            return Err(Error::Protected);
        }
        if identity.is_none() || !info.bundle_id.as_deref().is_some_and(looks_like_bundle_id) {
            return Err(Error::Incomplete);
        }
        let executable = info.executable.as_deref().ok_or(Error::Incomplete)?;
        if executable.contains(['/', '\\', '\0']) || matches!(executable, "." | "..") {
            return Err(Error::Incomplete);
        }
        app_removal(info, &self.env).map_err(|_| Error::Protected)?;
        match running.map(|apps| apps.state(executable)) {
            Some(AppState::Closed) => Ok(()),
            Some(AppState::Running) => Err(Error::Running),
            _ => Err(Error::Unknown),
        }
    }

    fn check_app(&self, app: &App) -> Result<(), Error> {
        if let Some(reason) = app.blocked {
            return Err(reason);
        }
        let info = &app.info;
        if !self.folders.contains(&info.folder)
            || !fs::symlink_metadata(&info.folder).is_ok_and(|meta| meta.is_dir())
            || file_identity(&info.path).ok() != app.identity
            || !installed::read_apps(&info.folder).is_ok_and(|(items, _)| items.contains(info))
        {
            return Err(Error::Changed);
        }
        Ok(())
    }

    fn remaining(&self, app: &App) -> Result<Vec<Found>, Error> {
        let info = &app.info;
        if !matches!(fs::symlink_metadata(&info.path), Err(e) if e.kind()==io::ErrorKind::NotFound)
        {
            return Err(Error::Present);
        }
        let (inventory, complete) = self.read();
        if !complete {
            return Err(Error::Inventory);
        }
        let id = info.bundle_id.as_deref().ok_or(Error::Incomplete)?;
        let exe = info.executable.as_ref().ok_or(Error::Incomplete)?;
        // A display name can itself be another app's identifier. Never
        // suggest an identifier-shaped name, or an app's active data folder.
        if inventory
            .iter()
            .any(|other| other.name.eq_ignore_ascii_case(id))
        {
            return Err(Error::Present);
        }
        let name = (!looks_like_bundle_id(&info.name)
            && !inventory.iter().any(|other| {
                other
                    .bundle_id
                    .as_deref()
                    .is_some_and(|other_id| other_id.eq_ignore_ascii_case(&info.name))
            }))
        .then_some(info.name.as_str());
        let mut found =
            leftovers(id, name, &self.env, &inventory, &self.indexed).map_err(|presence| {
                if presence == Presence::Present {
                    Error::Present
                } else {
                    Error::Inventory
                }
            })?;
        let mut seen = HashSet::new();
        found.retain(|file| seen.insert(file.path.clone()));
        for file in &mut found {
            // A missing executable check makes the engine keep every app item.
            file.requires_closed = vec![exe.clone()];
            file.suggested = false;
        }
        Ok(found)
    }

    fn plan(&self, found: &[Found]) -> Result<Plan, Error> {
        chosen_plan(
            found,
            &self.env,
            &self.places.exclusions_file,
            SystemTime::now(),
        )
        .map_err(|_| Error::Settings)
    }

    pub fn preview(&self, app: App) -> Result<Preview, Error> {
        self.check_app(&app)?;
        let found = app_removal(&app.info, &self.env).map_err(|_| Error::Protected)?;
        let plan = self.plan(&[found])?;
        let [item] = plan.candidates() else {
            return Err(Error::Protected);
        };
        if item.identity != app.identity || !item.directory {
            return Err(Error::Changed);
        }
        let ids = vec![item.id.clone()];
        self.prepare(app, plan, ids, false)
    }

    fn prepare(
        &self,
        app: App,
        plan: Plan,
        ids: Vec<String>,
        files: bool,
    ) -> Result<Preview, Error> {
        if ids.is_empty()
            || plan
                .candidates()
                .iter()
                .any(|c| c.disposal != Disposal::Trash)
        {
            return Err(Error::Changed);
        }
        let token = plan.issue_token(&ids).map_err(|_| Error::Changed)?;
        let mut preview = Preview {
            session: self.clone(),
            app,
            plan,
            ids,
            token,
            files,
            rows: Vec::new(),
        };
        let report = preview.run(true)?;
        if report.entries.len() != preview.ids.len()
            || report.entries.iter().any(|e| e.result != "simulated")
        {
            return Err(Error::Changed);
        }
        preview.rows = report.entries;
        Ok(preview)
    }
}

impl Preview {
    pub fn entries(&self) -> &[ReceiptEntry] {
        &self.rows
    }
    pub fn name(&self) -> &str {
        &self.app.info.name
    }
    pub fn files(&self) -> bool {
        self.files
    }
    pub fn system_trash(&self) -> bool {
        self.session.settings.system_trash
    }

    fn run(&mut self, simulate: bool) -> Result<Report, Error> {
        let s = &self.session;
        if self.files {
            // Reinstalling the app (or another member of its suite) invalidates
            // even an already displayed preview.
            let current = s.remaining(&self.app)?;
            for item in self
                .plan
                .candidates()
                .iter()
                .filter(|item| self.ids.contains(&item.id))
            {
                if !current.iter().any(|found| {
                    found.rule == item.rule && found.path.to_str() == item.path.as_deref()
                }) {
                    return Err(Error::Changed);
                }
            }
        } else {
            s.check_app(&self.app)?;
        }
        let exclusions = read_exclusions(&s.places.exclusions_file).map_err(|_| Error::Settings)?;
        let running = (s.running)().map_err(|_| Error::Unknown)?;
        s.eligible(&self.app.info, self.app.identity, Some(&running))?;
        let options = ExecuteOptions {
            simulate,
            now: SystemTime::now(),
            home: &s.home,
            exclusions: &exclusions.iter().map(String::as_str).collect::<Vec<_>>(),
            trash_dir: if s.settings.system_trash {
                &s.places.system_trash
            } else {
                &s.places.folder_trash
            },
            system_trash: s.settings.system_trash,
            vault_dir: &s.places.vault,
            journal_path: &s.places.journal,
            permanent_confirmed: false,
            retention: Duration::from_secs(u64::from(s.settings.retention_days) * 86_400),
            app_state: &|name| running.state(name),
            quarantine: None,
        };
        execute(&mut self.plan, &self.token, &self.ids, &options).map_err(|error| match error {
            crate::ExecuteError::Token(_) => Error::Changed,
            crate::ExecuteError::Journal(_) => Error::Journal,
        })
    }

    pub fn confirm(mut self) -> Result<Outcome, Error> {
        let report = self.run(false)?;
        Ok(Outcome {
            session: self.session,
            app: self.app,
            files: self.files,
            report,
        })
    }
}

pub(crate) fn protected_container(path: &std::path::Path) -> bool {
    path.file_name()
        .is_some_and(|name| crate::safety::document_package(name.as_encoded_bytes()))
        || path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
}

/// Bundle resources must not be removed independently of their application.
pub fn inside_bundle(path: &std::path::Path) -> bool {
    path.ancestors().skip(1).any(protected_container)
}

impl Inventory {
    /// Never interpret an untrusted bundle executable name as a relative path.
    pub fn executables(&self) -> Vec<std::path::PathBuf> {
        self.apps
            .iter()
            .filter_map(|app| {
                let info = app.info();
                executable_path(&info.path, info.executable.as_deref()?)
            })
            .collect()
    }
}

fn executable_path(bundle: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    let path = std::path::Path::new(name);
    if path.file_name()? != path.as_os_str() {
        return None;
    }
    let bin = bundle.join("Contents").join("MacOS").join(path);
    bin.symlink_metadata().ok()?.is_file().then_some(bin)
}

#[cfg(test)]
mod executable_tests {
    use super::*;
    #[test]
    fn bundle_metadata_cannot_select_an_outside_file() {
        let root = std::env::temp_dir();
        let outside = std::env::current_exe().expect("test");
        assert!(executable_path(&root, outside.to_str().expect("path")).is_none());
        for name in ["", "..", "../tool", "nested/file", "./file", "/tmp/test"] {
            assert!(executable_path(&root, name).is_none());
        }
    }
}
#[cfg(all(test, target_os = "macos"))]
#[path = "../tests/support/applications.rs"]
mod tests;
