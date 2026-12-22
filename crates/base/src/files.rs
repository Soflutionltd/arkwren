//! Folder searches share the same signed plan and trash execution as Cleaning.
use crate::{
    Candidate, Disposal, EnvMap, Found, Grant, Places, Plan, ReceiptEntry, Report, TokenError,
};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Search {
    Largest,
    Duplicates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Unreadable,
    Cancelled,
    LastCopy,
    Changed,
    Journal,
}

pub struct Results {
    order: Vec<(usize, usize)>,
    plan: Plan,
    places: Places,
    home: String,
    pub skipped: u64,
    pub examined: u64,
}

pub fn search(
    root: &Path,
    mode: Search,
    env: &EnvMap,
    places: &Places,
    stop: &AtomicBool,
) -> Result<Results, Error> {
    search_filtered(root, mode, env, places, stop, &crate::FileFilter::default())
}

pub fn search_filtered(
    root: &Path,
    mode: Search,
    env: &EnvMap,
    places: &Places,
    stop: &AtomicBool,
    filter: &crate::FileFilter,
) -> Result<Results, Error> {
    let home = env.get("HOME").ok_or(Error::Unreadable)?.to_owned();
    if !root.is_absolute() || !root.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(Error::Unreadable);
    }
    let failure = |_: crate::DiskError| {
        if stop.load(Ordering::Acquire) {
            Error::Cancelled
        } else {
            Error::Unreadable
        }
    };
    let (plan, examined, mut skipped, found) = match mode {
        Search::Largest => {
            let usage = crate::measure_filtered(
                root,
                &crate::MeasureOptions {
                    largest_files: 100,
                    ..Default::default()
                },
                Some(filter.clone()),
                stop,
                |_| {},
            )
            .map_err(failure)?;
            let found = usage
                .largest_files
                .into_iter()
                .map(|file| Found {
                    rule: "large-file".into(),
                    path: file.path,
                    scope: root.into(),
                    disposal: Disposal::Trash,
                    grant: Grant::Chosen,
                    requires_closed: Vec::new(),
                    suggested: false,
                })
                .collect::<Vec<_>>();
            let plan = crate::chosen_plan(&found, env, &places.exclusions_file, SystemTime::now())
                .map_err(|_| Error::Unreadable)?;
            if plan.candidates().iter().any(|c| c.directory) {
                return Err(Error::Changed);
            }
            (plan, usage.files, usage.unreadable, found.len())
        }
        Search::Duplicates => {
            let mut report =
                crate::find_duplicates(&[root.to_owned()], &Default::default(), stop, |_| {})
                    .map_err(failure)?;
            // Keep the entire group visible, including the copy to preserve.
            report.groups.retain(|group| {
                group
                    .files
                    .iter()
                    .any(|file| filter.matches(&file.path, group.size, file.modified))
            });
            let found = report.groups.iter().map(|g| g.files.len()).sum();
            // The signed guard stores the other paths for each candidate.
            // Bound their total memory, dropping whole groups, never splitting
            // a group in a way that could hide the last remaining copy.
            let mut budget = 32_usize * 1024 * 1024;
            let mut slots = 4096_usize;
            report.groups.retain(|group| {
                let count = group.files.len();
                if count > slots || stop.load(Ordering::Acquire) {
                    return false;
                }
                let bytes = group
                    .files
                    .iter()
                    .fold(0usize, |sum, f| {
                        sum.saturating_add(f.path.as_os_str().len() + std::mem::size_of::<String>())
                    })
                    .saturating_mul(count);
                if bytes > budget {
                    return false;
                }
                budget -= bytes;
                slots -= count;
                true
            });
            if stop.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let plan =
                crate::duplicate_plan(&report, env, &places.exclusions_file, SystemTime::now())
                    .map_err(|_| Error::Unreadable)?;
            (
                plan,
                report.files_seen,
                report.unreadable + report.cloud_only,
                found,
            )
        }
    };
    if stop.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    skipped += found.saturating_sub(plan.candidates().len()) as u64;
    // A signed plan is sorted by opaque id. Keep a separate presentation
    // order so identical files remain adjacent and larger files come first.
    let items = plan.candidates();
    let mut copies = std::collections::HashMap::new();
    for guard in items.iter().filter_map(|c| c.duplicate.as_ref()) {
        *copies.entry(guard.hash.as_str()).or_insert(0_u64) += 1;
    }
    let mut indices: Vec<_> = (0..items.len()).collect();
    indices.sort_by_key(|&i| {
        let c = &items[i];
        (
            std::cmp::Reverse(c.duplicate.as_ref().map_or(c.bytes, |guard| {
                c.bytes
                    .saturating_mul(copies[guard.hash.as_str()].saturating_sub(1))
            })),
            c.duplicate.as_ref().map(|d| &d.hash),
            c.path.as_deref(),
        )
    });
    let mut last = None;
    let mut group = 0;
    let order = indices
        .into_iter()
        .map(|i| {
            let hash = items[i].duplicate.as_ref().map(|d| &d.hash);
            if last != hash {
                group += 1;
                last = hash;
            }
            (i, group)
        })
        .collect();
    Ok(Results {
        order,
        plan,
        places: places.clone(),
        home,
        skipped,
        examined,
    })
}

impl Results {
    pub fn rows(&self) -> impl ExactSizeIterator<Item = (&Candidate, usize)> {
        self.order.iter().map(|&(i, g)| (&self.items()[i], g))
    }
    pub fn items(&self) -> &[Candidate] {
        self.plan.candidates()
    }
    /// Only select other eligible copies from this signed group.
    pub fn keep_copy(&self, keep: &str, selected: &mut std::collections::BTreeSet<String>) {
        let Some((_, group)) = self.rows().find(|(item, _)| item.id == keep) else {
            return;
        };
        if group == 0 {
            return;
        }
        selected.remove(keep);
        selected.extend(
            self.rows()
                .filter(|(item, g)| *g == group && item.id != keep)
                .map(|(item, _)| item.id.clone()),
        );
    }

    pub fn validate(&self, selection: &[String]) -> Result<(), Error> {
        self.plan.issue_token(selection).map(|_| ()).map_err(|e| {
            if e == TokenError::LastCopy {
                Error::LastCopy
            } else {
                Error::Changed
            }
        })
    }
    pub fn preview(mut self, selection: Vec<String>) -> Result<Preview, Error> {
        self.validate(&selection)?;
        let settings =
            crate::load_settings(&self.places.settings_file).map_err(|_| Error::Unreadable)?;
        let report = crate::clean_selection(
            &mut self.plan,
            &selection,
            &self.places,
            &settings,
            &self.home,
            true,
        )
        .map_err(|_| Error::Changed)?;
        if report.stopped
            || report.interrupted
            || report.entries.len() != selection.len()
            || report
                .entries
                .iter()
                .any(|e| e.result != "simulated" || e.disposal != "trash")
        {
            return Err(Error::Changed);
        }
        Ok(Preview {
            results: self,
            selection,
            settings,
            entries: report.entries,
        })
    }
}

pub struct Preview {
    results: Results,
    selection: Vec<String>,
    settings: crate::Settings,
    entries: Vec<ReceiptEntry>,
}
impl Preview {
    pub fn entries(&self) -> &[ReceiptEntry] {
        &self.entries
    }
    pub fn system_trash(&self) -> bool {
        self.settings.system_trash
    }
    pub fn cancel(self) -> Results {
        self.results
    }
    pub fn confirm(mut self) -> Result<Report, Error> {
        let r = &mut self.results;
        if crate::load_settings(&r.places.settings_file)
            .map_err(|_| Error::Unreadable)?
            .system_trash
            != self.settings.system_trash
        {
            return Err(Error::Changed);
        }
        crate::clean_selection(
            &mut r.plan,
            &self.selection,
            &r.places,
            &self.settings,
            &r.home,
            false,
        )
        .map_err(|_| Error::Journal)
    }
}
