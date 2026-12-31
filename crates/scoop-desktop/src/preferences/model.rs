//! Local drafts are intentionally separate from saved settings. Testing a URL,
//! selecting an index or browsing for an executable never writes a preference.
use crate::catalog::natural;
use scoop_engine::{
    Action, Bucket, CacheFile, ManagerId, PackageSource, Settings, valid_name, web_address,
};
use std::collections::{HashMap, HashSet};

pub(super) const EXAMPLE: &str = "https://gh-proxy.org/";

#[derive(Default, Copy, Clone, Eq, PartialEq, Debug)]
pub(super) enum Section {
    #[default]
    General,
    Managers,
    Downloads,
    Acceleration,
    Scoop,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Field {
    Root,
    Cli,
    Connections,
    Proxy,
    Dns,
    Adapter,
    Mirror,
    BucketName,
    BucketUrl,
}

impl Field {
    pub(super) fn value(self, settings: &Settings) -> String {
        match self {
            Self::Root => settings.root.as_deref().map(|p| p.display().to_string()),
            Self::Cli => settings.cli.as_deref().map(|p| p.display().to_string()),
            Self::Connections => Some(settings.connections.to_string()),
            Self::Proxy => settings.proxy.clone(),
            Self::Dns => settings.dns.clone(),
            Self::Adapter => settings.adapter.clone(),
            Self::Mirror => Some(settings.ghproxy_url.as_deref().unwrap_or(EXAMPLE).into()),
            Self::BucketName | Self::BucketUrl => None,
        }
        .unwrap_or_default()
    }
}

fn optional(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Start with the current snapshot so saving one section doesn't restore
/// unrelated controls to their values from when the settings page opened.
pub(super) fn path_settings(
    settings: &Settings,
    section: Section,
    read: impl Fn(Field) -> String,
) -> Option<Settings> {
    let mut next = settings.clone();
    match section {
        Section::Scoop => next.root = optional(&read(Field::Root)).map(Into::into),
        Section::Downloads => {
            next.cli = optional(&read(Field::Cli)).map(Into::into);
            next.connections = read(Field::Connections)
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|n| (1..=128).contains(n))?;
            next.proxy = optional(&read(Field::Proxy));
            next.dns = optional(&read(Field::Dns));
            next.adapter = optional(&read(Field::Adapter));
        }
        _ => return None,
    }
    Some(next)
}

pub(super) fn enable_manager(settings: &mut Settings, manager: ManagerId, enabled: bool) {
    settings.disabled_managers.retain(|id| id != manager.id());
    if !enabled {
        settings.disabled_managers.push(manager.id().to_owned());
    }
}

pub(super) fn select_index(
    settings: &mut Settings,
    manager: ManagerId,
    candidate: Option<&PackageSource>,
) {
    // The default alias follows the manager's own configuration. An explicit
    // source is always bound to the exact pair returned by Engine::sources.
    if let Some(source) = candidate.filter(|s| !s.name.eq_ignore_ascii_case(manager.id())) {
        settings.manager_sources.insert(manager, source.clone());
    } else {
        settings.manager_sources.remove(&manager);
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum BucketError {
    Name,
    Exists,
    Url,
}

pub(super) fn add_bucket(
    name: &str,
    url: &str,
    existing: &[Bucket],
) -> Result<Action, BucketError> {
    let name = name.trim();
    if !valid_name(name) {
        return Err(BucketError::Name);
    }
    if existing
        .iter()
        .any(|bucket| bucket.name.eq_ignore_ascii_case(name))
    {
        return Err(BucketError::Exists);
    }
    let url = optional(url);
    if let Some(raw) = &url {
        let address = web_address(raw).ok_or(BucketError::Url)?;
        if address.scheme() != "https"
            || address.query().is_some()
            || address.fragment().is_some()
            || raw.contains(['"', '\'', ';', '&', '|', '$', '<', '>'])
            || raw.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(BucketError::Url);
        }
    }
    Ok(Action::AddBucket {
        name: name.to_owned(),
        url,
    })
}

#[derive(Default, Copy, Clone, Debug, Eq, PartialEq)]
pub(super) enum By {
    App,
    Version,
    File,
    Modified,
    #[default]
    Size,
}

pub(super) fn obsolete_files<'a>(
    files: &[CacheFile],
    versions: impl IntoIterator<Item = (&'a str, Option<&'a str>, Option<&'a str>)>,
) -> HashSet<usize> {
    // A name can occur in multiple buckets. Keep every installed and latest
    // version, and never auto-classify an unknown package as an old download.
    let mut known: HashMap<String, HashSet<&str>> = HashMap::new();
    for (name, installed, latest) in versions {
        if installed.is_some() || latest.is_some() {
            known
                .entry(name.to_ascii_lowercase())
                .or_default()
                .extend(installed.into_iter().chain(latest));
        }
    }
    files
        .iter()
        .enumerate()
        .filter_map(|(i, file)| {
            known
                .get(&file.app.to_ascii_lowercase())
                .is_some_and(|set| !set.contains(file.version.as_str()))
                .then_some(i)
        })
        .collect()
}

#[derive(Clone, Eq, PartialEq, Debug)]
pub(super) struct CacheView {
    pub query: String,
    pub old: bool,
    pub by: By,
    pub descending: bool,
}

impl Default for CacheView {
    fn default() -> Self {
        Self {
            query: String::new(),
            old: false,
            by: By::Size,
            descending: true,
        }
    }
}

impl CacheView {
    pub fn sort(&mut self, by: By) {
        self.descending = if self.by == by {
            !self.descending
        } else {
            matches!(by, By::Size | By::Modified)
        };
        self.by = by;
    }

    pub fn indices(&self, files: &[CacheFile], obsolete: &HashSet<usize>) -> Vec<usize> {
        let query = self.query.trim().to_lowercase();
        let mut result: Vec<usize> = files
            .iter()
            .enumerate()
            .filter(|(i, f)| {
                (!self.old || obsolete.contains(i))
                    && (query.is_empty() || f.file.to_lowercase().contains(&query))
            })
            .map(|(i, _)| i)
            .collect();
        result.sort_unstable_by(|a, b| {
            let (a, b) = (&files[*a], &files[*b]);
            let comparison = match self.by {
                By::App => natural(&a.app, &b.app),
                By::Version => natural(&a.version, &b.version),
                By::File => natural(&a.file, &b.file),
                By::Modified => a.modified.cmp(&b.modified),
                By::Size => a.size.cmp(&b.size),
            };
            let ordered = if self.descending {
                comparison.reverse()
            } else {
                comparison
            };
            ordered.then_with(|| natural(&a.file, &b.file))
        });
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_a_section_preserves_unrelated_settings() {
        let settings = Settings {
            root: Some("old".into()),
            ghproxy_enabled: true,
            ghproxy_url: Some("https://mirror.example.org/".into()),
            ..Settings::default()
        };
        let next = path_settings(&settings, Section::Downloads, |field| match field {
            Field::Connections => " 128 ".into(),
            Field::Proxy => " system  ".into(),
            _ => "   ".into(),
        })
        .unwrap();
        assert_eq!(
            next,
            Settings {
                connections: 128,
                proxy: Some("system".into()),
                ..settings.clone()
            }
        );
        for bad in ["0", "129", "3.5", "", "65536", "-1"] {
            assert!(path_settings(&next, Section::Downloads, |_| bad.into()).is_none());
        }
        let blank = path_settings(&next, Section::Scoop, |_| " ".into()).unwrap();
        assert_eq!(blank, Settings { root: None, ..next });
    }

    #[test]
    fn switching_an_index_keeps_its_authority_and_does_not_mutate_other_managers() {
        let mut settings = Settings::default();
        let target = ManagerId::Winget;
        let source = PackageSource {
            name: "example".into(),
            url: "https://example.org/cache".into(),
        };
        select_index(&mut settings, target, Some(&source));
        enable_manager(&mut settings, ManagerId::Npm, false);
        enable_manager(&mut settings, ManagerId::Npm, false);
        assert_eq!(settings.disabled_managers, ["npm"]);
        assert_eq!(settings.manager_sources[&target], source);
        select_index(
            &mut settings,
            target,
            Some(&PackageSource {
                name: "WinGet".into(),
                url: "https://example.org/alt".into(),
            }),
        );
        assert!(settings.manager_sources.is_empty());
        assert_eq!(settings.disabled_managers, ["npm"]);
        enable_manager(&mut settings, ManagerId::Npm, true);
        assert!(settings.disabled_managers.is_empty());
    }

    #[test]
    fn validate_buckets_before_confirmation() {
        let buckets = [Bucket {
            name: "MAIN".into(),
            source: None,
            count: 0,
            path: Default::default(),
            updated: 0,
        }];
        assert_eq!(add_bucket("main", "", &buckets), Err(BucketError::Exists));
        assert_eq!(add_bucket("-x", "", &buckets), Err(BucketError::Name));
        for bad in [
            "http://example.org",
            "https://user:pw@example.org",
            "https://example.org/data?x",
            "file:///tmp/a",
            "https://example.org/a;cmd",
        ] {
            assert_eq!(add_bucket("tools", bad, &buckets), Err(BucketError::Url));
        }
        assert_eq!(
            add_bucket(" extras ", "  ", &buckets),
            Ok(Action::AddBucket {
                name: "extras".into(),
                url: None
            })
        );
        assert_eq!(
            add_bucket("tools", "https://example.org/tools.git", &buckets),
            Ok(Action::AddBucket {
                name: "tools".into(),
                url: Some("https://example.org/tools.git".into())
            })
        );
    }

    #[test]
    fn cleanup_protects_known_versions_and_unknown_manifests() {
        let files: Vec<_> = [
            ("git", "1", 12),
            ("Git", "2", 20),
            ("git", "3", 3),
            ("git", "4", 14),
            ("misc", "1", 21),
            ("other", "2", 3),
        ]
        .into_iter()
        .map(|(app, version, size)| CacheFile {
            file: format!("{app}#{version}#x"),
            app: app.into(),
            version: version.into(),
            size,
            modified: 0,
        })
        .collect();
        let old = obsolete_files(
            &files,
            [
                ("Git", Some("2"), Some("3")),
                ("git", None, Some("4")),
                ("other", None, None),
            ],
        );
        assert_eq!(old, HashSet::from([0]));
        let mut view = CacheView {
            query: " git ".into(),
            ..CacheView::default()
        };
        assert_eq!(view.indices(&files, &old), [1, 3, 0, 2]);
        view.sort(By::Size);
        assert_eq!(view.indices(&files, &old), [2, 0, 3, 1]);
        view.old = true;
        assert_eq!(view.indices(&files, &old), [0]);
        view.query = "misc".into();
        assert!(view.indices(&files, &old).is_empty());
    }
}
