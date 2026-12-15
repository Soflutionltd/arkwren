//! Receipt timeline. An action can only use the exact signed move shown.
use crate::{HistoryEntry, Places, ReceiptEntry, RestoreError};
use std::collections::HashSet;
use std::path::PathBuf;

pub struct Event {
    pub record: HistoryEntry,
    pub restore: Option<Restore>,
}
#[derive(Clone)]
pub struct Restore {
    journal: PathBuf,
    entry: ReceiptEntry,
}
impl Restore {
    pub fn item(&self) -> &ReceiptEntry {
        &self.entry
    }
    pub fn confirm(self, home: &str) -> Result<ReceiptEntry, RestoreError> {
        crate::act::restore_reviewed(&self.journal, &self.entry, home)
    }
}

pub fn timeline(places: &Places) -> std::io::Result<Vec<Event>> {
    let mut seen = HashSet::new();
    Ok(crate::history(&places.journal)?
        .into_iter()
        .rev()
        .map(|record| {
            let e = &record.entry;
            let restore = (seen.insert(e.id.clone())
                && matches!(e.result.as_str(), "moved" | "aborted")
                && matches!(e.disposal.as_str(), "trash" | "vault")
                && e.destination.is_some())
            .then(|| Restore {
                journal: places.journal.clone(),
                entry: e.clone(),
            });
            Event { record, restore }
        })
        .collect())
}
