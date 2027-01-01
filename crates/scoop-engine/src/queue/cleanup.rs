//! Mutations share the engine's queue exclusion. Never hold the state lock
//! while walking directories, querying Windows, or copying backups.
use super::{Engine, ManagerId, Report, Request, State, Subject, leftovers};
use crate::{
    Record,
    leftovers::{Change, Finding, Outcome},
};
use std::collections::HashSet;

struct Lease<'a>(&'a Engine);
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        self.0.shared.lock().cleaning = false;
        (self.0.shared.notify)(super::Notice::Tasks);
    }
}

impl State {
    pub(super) fn require_idle_cleanup(&self) -> Result<(), String> {
        if self.cleaning {
            Err("A recovery operation is running.".into())
        } else {
            Ok(())
        }
    }
    pub(super) fn removal(&self, req: &Request) -> Option<Subject> {
        let record = req
            .action
            .package_id()
            .and_then(|id| self.session(req.manager).index.installed(id));
        let mut subject = Subject::capture(req, &self.catalog, record)?;
        subject.enrich(self.session(ManagerId::Windows).index.records());
        Some(subject)
    }

    fn in_use(&self, subject: &Subject) -> bool {
        self.catalog
            .packages
            .iter()
            .any(|p| p.installed.is_some() && subject.matches(&p.name))
            || self.sessions.iter().any(|(manager, session)| {
                *manager != ManagerId::Windows
                    && session.index.records().any(|p| subject.matches(&p.name))
            })
    }
}

fn windows_apps() -> Result<Vec<Record>, String> {
    #[cfg(windows)]
    {
        crate::managers::windows::installed()
    }
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }
}

fn verify_absent(subject: &Subject, records: &[Record]) -> Result<(), String> {
    for p in records.iter().filter(|p| subject.recognizes(p)) {
        if subject.is_broken()
            && p.id == subject.id
            && p.program.as_ref().is_some_and(|app| app.broken)
        {
            continue;
        }
        return Err(format!(
            "{} is still registered. Uninstall it first.",
            subject.name
        ));
    }
    // A user may have already quarantined the broken registration as a
    // separate action. A missing key cannot authorize another registration:
    // the vault re-reads its original address and stamp before moving it.
    Ok(())
}

impl Engine {
    pub fn scan_leftovers(&self, name: &str) -> Result<Report, String> {
        let subject = Subject::named(name)?;
        let records = windows_apps()?;
        let subject = records
            .iter()
            .find(|r| subject.matches(&r.name))
            .and_then(Subject::broken)
            .unwrap_or(subject);
        self.inspect(&subject, &records)
    }

    pub fn broken_registrations(&self) -> Result<Report, String> {
        let records = windows_apps()?;
        let mut report = Report::default();
        for r in &records {
            if let Some(subject) = Subject::broken(r) {
                match self.inspect(&subject, &records) {
                    Ok(items) => report.extend(items),
                    Err(err) => {
                        report.skipped += 1;
                        if report.issues.len() < 12 {
                            report.issues.push(err)
                        }
                    }
                }
            }
        }
        Ok(report)
    }

    pub fn scan_uninstalled(&self, id: u64) -> Result<Report, String> {
        let subject = self
            .shared
            .lock()
            .tasks
            .iter()
            .find(|t| t.id == id && !t.phase.active())
            .and_then(|t| t.removal.clone())
            .ok_or("Uninstall record unavailable")?;
        let records = windows_apps()?;
        let subject = records
            .iter()
            .find(|r| subject.matches(&r.name))
            .and_then(Subject::broken)
            .unwrap_or(subject);
        self.inspect(&subject, &records)
    }

    fn inspect(&self, subject: &Subject, records: &[Record]) -> Result<Report, String> {
        verify_absent(subject, records)?;
        let state = self.shared.lock();
        if state.in_use(subject) {
            return Err(format!(
                "{} is still installed. Uninstall it first.",
                subject.name
            ));
        }
        let catalog = state.catalog.clone();
        drop(state);
        Ok(leftovers::scan(subject, &catalog))
    }

    pub fn quarantine_history(&self) -> Report {
        leftovers::history(&self.catalog())
    }
    pub fn change_leftovers(&self, change: Change, items: &[Finding]) -> Result<Outcome, String> {
        if items.is_empty() || items.len() > 2000 {
            return Err("Select between 1 and 2,000 items.".into());
        }
        let catalog = {
            let mut state = self.shared.lock();
            state.require_idle_cleanup()?;
            if state.refreshing || !state.stops.is_empty() {
                return Err("Wait for package operations to finish.".into());
            }
            state.cleaning = true;
            state.catalog.clone()
        };
        let _lease = Lease(self);
        if change == Change::Quarantine {
            let registered = windows_apps()?;
            let mut checked = HashSet::new();
            for item in items {
                let subject = &item.subject;
                if registered
                    .iter()
                    .any(|p| p.id != subject.id && item.contains_installation(p))
                {
                    return Err(format!(
                        "{} contains another installed application.",
                        item.path
                    ));
                }
                if checked.insert(std::sync::Arc::as_ptr(subject)) {
                    verify_absent(subject, &registered)?;
                    if self.shared.lock().in_use(subject) {
                        return Err(format!(
                            "{} has been reinstalled. Scan again.",
                            subject.name
                        ));
                    }
                    if subject.manager == Some(ManagerId::Scoop) {
                        let env = &catalog.environment;
                        if [env.root.as_path(), env.global.as_path()]
                            .into_iter()
                            .any(|root| {
                                root.join("apps")
                                    .join(&subject.name)
                                    .join("current")
                                    .symlink_metadata()
                                    .is_ok()
                            })
                        {
                            return Err("The Scoop application is still installed.".into());
                        }
                    }
                }
            }
        }
        Ok(leftovers::change(&catalog, change, items))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_new_installation_or_a_repaired_uninstaller_blocks_an_old_scan() {
        let named = Subject::named("Willow Reader").unwrap();
        let mut p = Record {
            id: "broken".into(),
            name: "Willow Reader".into(),
            program: Some(crate::WindowsProgram::example("Willow Reader", true)),
            ..Default::default()
        };
        assert!(verify_absent(&named, &[]).is_ok());
        assert!(verify_absent(&named, std::slice::from_ref(&p)).is_err());
        let broken = Subject::broken(&p).unwrap();
        assert!(verify_absent(&broken, std::slice::from_ref(&p)).is_ok());
        p.program.as_mut().unwrap().broken = false;
        assert!(verify_absent(&broken, std::slice::from_ref(&p)).is_err());
        p.name = "Renamed Reader".into();
        p.id = "different".into();
        assert!(verify_absent(&broken, &[p]).is_err());
        assert!(verify_absent(&broken, &[]).is_ok());
    }
}
