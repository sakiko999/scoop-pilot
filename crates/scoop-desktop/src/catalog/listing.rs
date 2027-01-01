//! Filtering and ordering do not clone packages. The list and the inspector
//! resolve indices against the same snapshot, even when offers are grouped.
use super::{Index, Row};
use scoop_engine::ManagerId;
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum View {
    #[default]
    Installed,
    Catalog,
    Updates,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Group {
    None,
    Manager,
    #[default]
    Status,
    Source,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Sort {
    #[default]
    Name,
    Installed,
    Latest,
    Source,
    Status,
    Size,
    Updated,
}

/// Declaration order is also the status section order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Status {
    Update,
    Current,
    Held,
    Broken,
    Missing,
    Available,
    Unsupported,
    Multiple,
}

impl Status {
    pub const ALL: [Self; 8] = [
        Self::Update,
        Self::Current,
        Self::Held,
        Self::Broken,
        Self::Missing,
        Self::Available,
        Self::Unsupported,
        Self::Multiple,
    ];

    pub fn label(self, zh: bool) -> &'static str {
        let (cn, en) = match self {
            Self::Update => ("可更新", "Update"),
            Self::Current => ("已安装", "Installed"),
            Self::Held => ("已锁定", "Held"),
            Self::Broken => ("安装异常", "Incomplete"),
            Self::Missing => ("来源缺失", "Missing source"),
            Self::Available => ("未安装", "Available"),
            Self::Unsupported => ("不兼容", "Unsupported"),
            Self::Multiple => ("多条记录", "Multiple"),
        };
        if zh { cn } else { en }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Update => "update",
            Self::Current => "current",
            Self::Held => "held",
            Self::Broken => "broken",
            Self::Missing => "missing",
            Self::Available => "available",
            Self::Unsupported => "unsupported",
            Self::Multiple => "multiple",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filters {
    pub view: View,
    pub manager: Option<ManagerId>,
    pub source: Option<(ManagerId, String)>,
    pub arch: String,
    pub starred: bool,
    pub status: Option<Status>,
    pub global: Option<bool>,
    pub sort: Sort,
    pub desc: bool,
    pub group: Group,
}

#[derive(Debug, Clone, Default)]
pub struct Listing {
    pub visible: Vec<usize>,
    pub groups: Vec<Section>,
    pub related: HashMap<usize, Vec<usize>>,
}

#[derive(Debug, Clone, Default)]
pub struct Section {
    pub key: String,
    pub status: Option<Status>,
    pub entries: Vec<usize>,
}

pub fn arch_label(arch: &str) -> &str {
    match arch {
        "64bit" => "x64",
        "32bit" => "x86",
        "arm64" => "ARM64",
        _ => arch,
    }
}

enum Term<'a> {
    Text(&'a str),
    Manager(&'a str),
    Ecosystem(&'a str),
    Source(&'a str),
    Arch(&'a str),
    Is(&'a str),
}

impl<'a> Term<'a> {
    fn parse(word: &'a str) -> Self {
        let Some((kind, value)) = word.split_once(':') else {
            return Self::Text(word);
        };
        match kind {
            "manager" => Self::Manager(value),
            "ecosystem" => Self::Ecosystem(value),
            "source" | "bucket" => Self::Source(value),
            "arch" => Self::Arch(value),
            "is" => Self::Is(value),
            _ => Self::Text(word),
        }
    }

    fn in_scope(&self, manager: ManagerId, source: &str) -> bool {
        match self {
            Self::Manager(id) => *id == manager.id(),
            Self::Ecosystem(id) => *id == manager.ecosystem(),
            Self::Source(name) => source.eq_ignore_ascii_case(name),
            _ => true,
        }
    }

    fn matches(&self, row: &Row, view: View, stars: &HashSet<String>) -> bool {
        match self {
            // A remote manager may match a tag or alias absent from its columns.
            Self::Text(word) => {
                (view == View::Catalog && row.online_match) || row.search.contains(word)
            }
            Self::Arch(arch) => matches_arch(&row.arch, arch),
            Self::Is("installed") => row.installed.is_some(),
            Self::Is("starred") => stars.contains(&row.key),
            Self::Is("global") => row.global,
            Self::Is(status) => *status == row.status.code(),
            _ => self.in_scope(row.manager, &row.source),
        }
    }
}

/// Send only the user's free text to remote managers, preserving its case.
pub fn search_text(query: &str) -> String {
    query
        .split_whitespace()
        .filter(|word| matches!(Term::parse(&word.to_ascii_lowercase()), Term::Text(_)))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn matches_source(manager: ManagerId, source: &str, query: &str, filters: &Filters) -> bool {
    filters.includes_source(manager, source)
        && query
            .to_ascii_lowercase()
            .split_whitespace()
            .all(|word| Term::parse(word).in_scope(manager, source))
}

fn matches_arch(arch: &str, value: &str) -> bool {
    !arch.is_empty()
        && (arch.eq_ignore_ascii_case(value) || arch_label(arch).eq_ignore_ascii_case(value))
}

impl Filters {
    pub fn combine_targets(&self) -> bool {
        self.view == View::Catalog && self.group == Group::None
    }

    fn includes_source(&self, manager: ManagerId, source: &str) -> bool {
        self.manager.is_none_or(|m| m == manager)
            && self
                .source
                .as_ref()
                .is_none_or(|(m, name)| *m == manager && name.eq_ignore_ascii_case(source))
    }

    fn matches(&self, row: &Row, stars: &HashSet<String>, terms: &[Term<'_>]) -> bool {
        let in_view = match self.view {
            View::Installed => row.installed.is_some(),
            View::Updates => row.has_update,
            View::Catalog => row.status != Status::Missing || row.latest.is_some(),
        };
        in_view
            && self.includes_source(row.manager, &row.source)
            && (self.arch.is_empty() || matches_arch(&row.arch, &self.arch))
            && self.status.is_none_or(|s| s == row.status)
            && (!self.starred || stars.contains(&row.key))
            && self
                .global
                .is_none_or(|global| row.installed.is_some() && global == row.global)
            && terms.iter().all(|term| term.matches(row, self.view, stars))
    }
}

// Compare digit runs by magnitude without assuming they fit in an integer.
// This is display ordering only. The engine owns version eligibility.
pub(crate) fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    while let (Some(&x), Some(&y)) = (a.first(), b.first()) {
        let order = if x.is_ascii_digit() && y.is_ascii_digit() {
            let (x, rest_a) = digits(a);
            let (y, rest_b) = digits(b);
            (a, b) = (rest_a, rest_b);
            x.len().cmp(&y.len()).then_with(|| x.cmp(y))
        } else {
            (a, b) = (&a[1..], &b[1..]);
            x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase())
        };
        if !order.is_eq() {
            return order;
        }
    }
    a.len().cmp(&b.len())
}

fn digits(text: &[u8]) -> (&[u8], &[u8]) {
    let n = text.iter().take_while(|c| c.is_ascii_digit()).count();
    let (number, rest) = text.split_at(n);
    let zeros = number.iter().take_while(|&&c| c == b'0').count();
    (&number[zeros..], rest)
}

fn relevance(row: &Row, words: &[&str]) -> u8 {
    let name = row.name.to_lowercase();
    if words.contains(&name.as_str()) || words.contains(&row.id.to_lowercase().as_str()) {
        0
    } else if words.iter().any(|s| name.starts_with(s)) {
        1
    } else if words.iter().any(|s| name.contains(s)) {
        2
    } else {
        3
    }
}

fn compare(a: &Row, b: &Row, filters: &Filters) -> Ordering {
    let order = match filters.sort {
        Sort::Name => natural(&a.name, &b.name),
        Sort::Installed => natural(
            a.installed.as_deref().unwrap_or_default(),
            b.installed.as_deref().unwrap_or_default(),
        ),
        Sort::Latest => natural(
            a.latest.as_deref().unwrap_or_default(),
            b.latest.as_deref().unwrap_or_default(),
        ),
        Sort::Source => {
            natural(a.manager.name(), b.manager.name()).then_with(|| natural(&a.source, &b.source))
        }
        Sort::Size => a.size.cmp(&b.size),
        Sort::Updated => a.date_key().cmp(&b.date_key()),
        Sort::Status => a.status.cmp(&b.status),
    };
    (if filters.desc { order.reverse() } else { order })
        .then_with(|| natural(&a.name, &b.name))
        .then_with(|| a.key.cmp(&b.key))
}

impl Index {
    #[cfg(test)]
    pub fn view(
        &self,
        query: &str,
        filters: &Filters,
        stars: &HashSet<String>,
        selected: Option<&str>,
    ) -> Listing {
        self.view_with_marks(query, filters, stars, selected, &HashSet::new())
    }

    pub fn view_with_marks(
        &self,
        query: &str,
        filters: &Filters,
        stars: &HashSet<String>,
        selected: Option<&str>,
        marks: &HashSet<String>,
    ) -> Listing {
        let query = query.to_lowercase();
        let terms: Vec<_> = query.split_whitespace().map(Term::parse).collect();
        let mut visible = Vec::new();
        let mut related = HashMap::new();
        let combine = filters.combine_targets();
        let mut families = HashMap::<_, Vec<usize>>::new();
        for (i, row) in self.rows.iter().enumerate() {
            if !filters.matches(row, stars, &terms) {
                continue;
            }
            if row.instance.is_some() {
                let family = (row.manager.ecosystem(), row.id.to_ascii_lowercase());
                families.entry(family).or_default().push(i);
                if combine {
                    continue;
                }
            }
            visible.push(i);
        }

        if !self.desktop_pairs.is_empty() {
            let mut hide = HashSet::new();
            for &(preferred, native) in &self.desktop_pairs {
                let a = &self.rows[preferred];
                let b = &self.rows[native];
                if !filters.matches(a, stars, &terms) || !filters.matches(b, stars, &terms) {
                    continue;
                }
                let choice = if selected == Some(&b.key) || marks.contains(&b.key) {
                    native
                } else {
                    preferred
                };
                hide.insert(if choice == native { preferred } else { native });
                related.insert(choice, vec![preferred, native]);
            }
            visible.retain(|i| !hide.contains(i));
        }
        for mut family in families.into_values() {
            family.sort_unstable_by_key(|&i| self.rows[i].manager);
            if combine {
                // Focusing a different package must not move a checked offer
                // back to a different global installation when results refresh.
                let chosen = family
                    .iter()
                    .copied()
                    .find(|&i| Some(self.rows[i].key.as_str()) == selected)
                    .or_else(|| {
                        family
                            .iter()
                            .copied()
                            .find(|&i| marks.contains(&self.rows[i].key))
                    })
                    .or_else(|| {
                        family
                            .iter()
                            .copied()
                            .find(|&i| self.rows[i].installed.is_some())
                    })
                    .unwrap_or(family[0]);
                visible.push(chosen);
            }
            if family.len() > 1 {
                for &i in &family {
                    related.insert(i, family.clone());
                }
            }
        }
        let words: Vec<_> = terms
            .iter()
            .filter_map(|t| match t {
                Term::Text(word) => Some(*word),
                _ => None,
            })
            .collect();
        let rank = if filters.sort == Sort::Name && !filters.desc && !words.is_empty() {
            let mut rank = vec![0; self.rows.len()];
            for &i in &visible {
                rank[i] = relevance(&self.rows[i], &words);
            }
            Some(rank)
        } else {
            None
        };
        visible.sort_unstable_by(|&a, &b| {
            rank.as_ref()
                .map_or(Ordering::Equal, |r| r[a].cmp(&r[b]))
                .then_with(|| compare(&self.rows[a], &self.rows[b], filters))
        });
        let groups = self.groups(&visible, filters.group);
        if groups.len() > 1 {
            visible.clear();
            visible.extend(
                groups
                    .iter()
                    .flat_map(|section| section.entries.iter().copied()),
            );
        }
        Listing {
            visible,
            groups,
            related,
        }
    }

    fn groups(&self, visible: &[usize], group: Group) -> Vec<Section> {
        if group == Group::None {
            return if visible.is_empty() {
                Vec::new()
            } else {
                vec![Section {
                    entries: visible.to_owned(),
                    ..Section::default()
                }]
            };
        }
        let mut sections = HashMap::<String, Section>::new();
        for &i in visible {
            let row = &self.rows[i];
            let key = match group {
                Group::Manager => row.manager.name().to_owned(),
                Group::Status => row.status.code().to_owned(),
                Group::Source => row.source_label(),
                Group::None => unreachable!(),
            };
            sections.entry(key).or_default().entries.push(i);
        }
        let mut groups: Vec<_> = sections
            .into_iter()
            .map(|(key, mut section)| {
                section.key = key;
                if group == Group::Status {
                    section.status = Some(self.rows[section.entries[0]].status);
                }
                section
            })
            .collect();
        groups.sort_unstable_by(|a, b| {
            a.status
                .cmp(&b.status)
                .then_with(|| natural(&a.key, &b.key))
        });
        groups
    }
}
