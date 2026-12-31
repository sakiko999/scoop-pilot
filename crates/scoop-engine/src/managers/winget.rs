//! WinGet CLI adapter. Resolve exact source IDs and disallow ambiguous writes.
mod sources;
use super::{Index, Installation, Inventory, PackageManager, PackageSource, ReadScope, Record};
use crate::{Action as Change, Catalog};
use crate::{
    Backend, Environment, Request, Settings, ghproxy,
    mdm::{self, Event},
    now, process, valid_name,
};
use sources::DEFAULT;

use std::{
    collections::HashMap,
    fs,
    path::Path,
    process::{Command, ExitStatus},
    sync::atomic::AtomicBool,
    time::Duration,
};
use unicode_width::UnicodeWidthStr;

const NO_MATCH: u32 = 0x8A150014;
const NO_UPDATE: u32 = 0x8A15002B;
const MAX_OUTPUT: usize = 4 * 1024 * 1024;
const QUERY_LIMIT: Duration = Duration::from_secs(75);
pub(crate) const MDM_ID: &str = "AhmedNefzaoui.MisterDownloadManager";

pub(crate) fn valid_id(id: &str) -> bool {
    valid_name(id) && id.contains('.') && id.split('.').all(|part| !part.is_empty())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Action {
    Install,
    Upgrade,
    Uninstall,
    Pin,
    Unpin,
    Sync,
}

pub(super) struct WinGet;

fn operation(req: &Request) -> Result<(Action, &str), String> {
    Ok(match &req.action {
        Change::Install { id } => (Action::Install, id),
        Change::Update { id } => (Action::Upgrade, id),
        Change::Uninstall { id } => (Action::Uninstall, id),
        Change::Hold { id } => (Action::Pin, id),
        Change::Unhold { id } => (Action::Unpin, id),
        Change::Sync => (Action::Sync, ""),
        Change::InstallMdm => (Action::Install, MDM_ID),
        _ => return Err("Unsupported WinGet operation".into()),
    })
}

impl PackageManager for WinGet {
    fn detect(&self, _: &Environment) -> Option<std::path::PathBuf> {
        crate::paths::on_path("winget.exe").or_else(|| {
            let alias =
                crate::paths::env_path("LOCALAPPDATA")?.join("Microsoft/WindowsApps/winget.exe");
            // App Installer uses a Windows execution alias (a reparse point).
            alias
                .symlink_metadata()
                .is_ok_and(|m| !m.is_dir())
                .then_some(alias)
        })
    }
    fn sources(&self, catalog: &Catalog) -> Result<Vec<PackageSource>, String> {
        sources::configured(executable(&catalog.environment)?, &AtomicBool::new(false))
    }
    fn test_source(&self, source: &PackageSource) -> Result<u64, String> {
        sources::probe(source)
    }
    fn inventory(&self, scope: &ReadScope, _: bool) -> Result<Inventory, String> {
        let (exe, source) = connection(scope)?;
        inventory(exe, source)
    }
    fn search(&self, scope: &ReadScope, query: &str) -> Result<Inventory, String> {
        let (exe, source) = connection(scope)?;
        search(exe, source, query)
    }
    fn details(&self, scope: &ReadScope, id: &str) -> Result<String, String> {
        let (exe, source) = connection(scope)?;
        show(exe, source, id, &AtomicBool::new(false))
    }
    fn authorize(&self, req: &Request, catalog: &Catalog, index: &Index) -> Result<(), String> {
        executable(&catalog.environment)?;
        let (verb, id) = operation(req)?;
        arguments(
            verb,
            id,
            req.source.as_ref().map_or(DEFAULT, |s| s.name.as_str()),
        )?;
        if matches!(req.action, Change::Sync | Change::InstallMdm) {
            return Ok(());
        }
        if !index.ready {
            return Err("Refresh the WinGet inventory first".into());
        }
        index.authorize(req)
    }
    fn destination(&self, req: &Request, _: &Catalog) -> Option<String> {
        operation(req).ok().map(|(_, id)| id.to_ascii_lowercase())
    }
    fn execute(
        &self,
        req: &Request,
        catalog: &Catalog,
        settings: &Settings,
        stop: &AtomicBool,
        emit: &mut dyn FnMut(Event),
    ) -> Result<(), String> {
        let (verb, id) = operation(req)?;
        // Installing the downloader itself must work when it isn't installed yet.
        if matches!(req.action, Change::InstallMdm) {
            let bootstrap = Settings {
                backend: Backend::Native,
                ..settings.clone()
            };
            return run(&catalog.environment, verb, id, &bootstrap, stop, emit);
        }
        run(&catalog.environment, verb, id, settings, stop, emit)
    }
}

fn connection(scope: &ReadScope) -> Result<(&Path, &str), String> {
    let exe = executable(&scope.catalog.environment)?;
    let source = sources::resolve(exe, scope.source.as_ref(), &AtomicBool::new(false))?;
    Ok((exe, source))
}

pub(crate) fn executable(env: &Environment) -> Result<&Path, String> {
    env.tool(super::ManagerId::Winget)
        .filter(|p| env.windows && p.is_absolute())
        .ok_or_else(|| "WinGet unavailable".into())
}

fn exit_error(status: ExitStatus) -> String {
    let code = status.code().unwrap_or(-1) as u32;
    let why = match code {
        NO_MATCH => "No matching package",
        NO_UPDATE => "No applicable update",
        0x8A15000F => "Source data missing. Update the WinGet source.",
        0x8A150010 => "No applicable installer",
        0x8A150041 => "Package agreements not accepted",
        0x8A150046 => {
            "Review the selected source agreements in a terminal with winget source update --name <source>"
        }
        _ => "Command failed",
    };
    format!("WinGet 0x{code:08X} · {why}")
}

fn clean(line: &str) -> String {
    // Old clients print a spinner and a progress bar even on redirected output.
    let last = line.rsplit('\r').next().unwrap_or("");
    let mut chars = last.chars().peekable();
    let mut out = String::new();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.next_if_eq(&'[').is_some() {
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        } else if !ch.is_control() && ch != '\u{feff}' {
            out.push(ch)
        }
    }
    if matches!(out.trim(), "" | "-" | "|" | "\\" | "/") || out.contains('█') || out.contains('▒')
    {
        return String::new();
    }
    out.trim_end().to_owned()
}

fn read(exe: &Path, source: &str, args: &[&str], stop: &AtomicBool) -> Result<String, String> {
    let mut cmd = Command::new(exe);
    cmd.args(args);
    let export = args == ["source", "export"];
    if export {
        cmd.arg("--disable-interactivity");
    } else if args != ["--version"] {
        cmd.args(["--source", source, "--disable-interactivity"]);
    }
    let mut output = String::new();
    let mut errors = String::new();
    let status = process::monitor(
        cmd,
        stop,
        Some(if export {
            Duration::from_secs(12)
        } else {
            QUERY_LIMIT
        }),
        |s, err| {
            let target = if err { &mut errors } else { &mut output };
            if target.len() >= MAX_OUTPUT {
                return;
            }
            let s = clean(s);
            if !s.is_empty() {
                target.push_str(&s);
                target.push('\n')
            }
        },
        || {},
    )?;
    process::checked(stop)?;
    if !status.success() {
        if matches!(status.code().map(|v| v as u32), Some(NO_MATCH | NO_UPDATE))
            && matches!(args.first(), Some(&"list" | &"search"))
        {
            return Ok(String::new());
        }
        let detail = if errors.is_empty() { output } else { errors };
        let summary = detail
            .trim()
            .lines()
            .rev()
            .take(3)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" · ");
        return Err(format!(
            "{} · {}",
            exit_error(status),
            summary.chars().take(480).collect::<String>()
        ));
    }
    if output.len() >= MAX_OUTPUT {
        return Err("WinGet output exceeds 4 MiB".into());
    }
    Ok(output)
}

// WinGet's CLI uses display columns, not UTF-8 byte offsets. The first
// three columns always contain name, ID and version. In the upgrade view,
// the fourth is the new version. Search can have a separate Match column.
fn columns(header: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut gap = true;
    for (i, ch) in header.char_indices() {
        if gap && !ch.is_whitespace() {
            starts.push(header[..i].width())
        }
        gap = ch.is_whitespace()
    }
    starts
}

fn cell(line: &str, from: usize, until: Option<usize>) -> &str {
    if line.is_ascii() {
        return line
            .get(from..until.unwrap_or(line.len()).min(line.len()))
            .unwrap_or_default()
            .trim();
    }
    // WinGet pads each field with ASCII spaces. Only inspect boundaries
    // at the start or end of a field so combining marks stay attached.
    let mut first = None;
    let mut last = line.len();
    for (idx, c) in line.char_indices() {
        if c != ' ' && idx != 0 && line.as_bytes()[idx - 1] != b' ' {
            continue;
        }
        let col = line[..idx].width();
        if first.is_none() && col >= from {
            first = Some(idx)
        }
        if until.is_some_and(|end| col >= end) {
            last = idx;
            break;
        }
    }
    line.get(first.unwrap_or(last)..last).unwrap_or("").trim()
}

fn architecture(name: &str) -> Option<String> {
    // Only use explicit tokens. Host bitness is not the installed architecture.
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .map(|v| v.to_ascii_lowercase())
        .find(|v| matches!(v.as_str(), "x86" | "x64" | "arm64"))
}

fn add_installation(item: &mut Record, name: &str, version: &str) {
    item.add_installation(
        architecture(&item.name),
        Installation {
            version: version.into(),
            arch: architecture(name),
            location: None,
        },
        name,
    )
}

fn table(text: &str, upgrades: bool, source: &str) -> Result<Inventory, String> {
    let mut out = Inventory::default();
    if text.trim().is_empty() {
        return Ok(out);
    }
    let lines: Vec<_> = text.lines().collect();
    let separator = |s: &str| s.len() >= 8 && s.bytes().all(|c| c == b'-');
    let Some(mid) = lines.iter().position(|s| separator(s)) else {
        if upgrades {
            return Ok(out);
        }
        return Err(format!(
            "Unrecognized WinGet table · {}",
            text.trim().chars().take(160).collect::<String>()
        ));
    };
    // Additional tables describe pins or upgrades needing explicit action.
    // Do not turn those into a bulk upgrade. If only the latter are printed,
    // a heading precedes the first table.
    if upgrades && mid > 1 && lines[mid - 2].trim_end().ends_with([':', '：']) {
        return Ok(out);
    }
    let header = mid
        .checked_sub(1)
        .and_then(|i| lines.get(i))
        .ok_or("Missing WinGet header")?;
    let starts = columns(header);
    if starts.len() < 3 || (upgrades && starts.len() < 4) {
        return Err("Incomplete WinGet header".into());
    }
    let mut ids = HashMap::<String, usize>::new();
    for line in lines.iter().skip(mid + 1) {
        if separator(line) || line.trim().starts_with('<') {
            break;
        }
        let field = |i: usize| cell(line, starts[i], starts.get(i + 1).copied());
        let id = field(1);
        let name = field(0);
        let version = field(2);
        let new = if upgrades { Some(field(3)) } else { None };
        if !valid_id(id)
            || name.is_empty()
            || version.is_empty()
            || version.contains('…')
            || new
                .is_some_and(|v| v.is_empty() || v.contains('…') || v.eq_ignore_ascii_case(source))
        {
            if !upgrades && !line.trim().is_empty() {
                out.ignored += 1
            }
            continue;
        }
        let key = id.to_ascii_lowercase();
        if let Some(&index) = ids.get(&key) {
            add_installation(&mut out.packages[index], name, version);
            continue;
        }
        ids.insert(key, out.packages.len());
        out.packages.push(Record {
            id: id.to_owned(),
            name: name.to_owned(),
            version: version.to_owned(),
            available: new.map(str::to_owned),
            pin: None,
            multiple: false,
            ..Record::default()
        });
    }
    Ok(out)
}

// Older WinGet releases print uncorrelated ARP records even with --source
// and ellipsize long IDs on redirected output. The official source export
// gives us unabridged identifiers. Never guess one from a displayed prefix.
fn exported(exe: &Path, source: &str, stop: &AtomicBool) -> Result<serde_json::Value, String> {
    let dir = tempfile::Builder::new()
        .prefix("pilot-catalog-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let path = dir.path().join("winget.json");
    let out = path.to_str().ok_or("Invalid temporary filename")?;
    read(
        exe,
        source,
        &["export", "--include-versions", "--output", out],
        stop,
    )?;
    if fs::metadata(&path).map_err(|e| e.to_string())?.len() > MAX_OUTPUT as u64 {
        return Err("WinGet export exceeds 4 MiB".into());
    }
    crate::read_json(&path).map_err(|e| e.to_string())
}

fn reconcile(list: &mut Inventory, data: &serde_json::Value, selected: &str) -> Result<(), String> {
    let groups = data["Sources"].as_array().ok_or("Missing WinGet sources")?;
    let source = groups.iter().find(|s| {
        s["SourceDetails"]["Name"]
            .as_str()
            .is_some_and(|name| name.eq_ignore_ascii_case(selected))
    });
    if groups.is_empty() && list.packages.is_empty() {
        list.ignored = 0;
        return Ok(());
    }
    let entries = source
        .and_then(|s| s["Packages"].as_array())
        .ok_or("Missing WinGet community export")?;
    let mut ids = HashMap::<String, usize>::new();
    let mut known: HashMap<_, _> = list
        .packages
        .drain(..)
        .map(|p| (p.id.to_ascii_lowercase(), p))
        .collect();
    list.ignored = 0;
    for entry in entries {
        let Some(id) = entry["PackageIdentifier"].as_str().filter(|v| valid_id(v)) else {
            list.ignored += 1;
            continue;
        };
        let key = id.to_ascii_lowercase();
        let occurrence = ids.entry(key.clone()).or_default();
        *occurrence += 1;
        if *occurrence > 1 {
            if let Some(item) = list
                .packages
                .iter_mut()
                .find(|p| p.id.eq_ignore_ascii_case(id))
            {
                if item.installations.len() < *occurrence
                    && let Some(v) = entry["Version"].as_str()
                    && !v.is_empty()
                {
                    add_installation(item, "", v)
                }
                item.multiple = true;
                item.available = None;
            }
            continue;
        }
        if let Some(mut item) = known.remove(&key) {
            item.id = id.to_owned();
            list.packages.push(item)
        } else if let Some(version) = entry["Version"].as_str().filter(|v| !v.is_empty()) {
            list.packages.push(Record {
                id: id.into(),
                name: id.into(),
                version: version.into(),
                available: None,
                pin: None,
                multiple: false,
                ..Record::default()
            })
        } else {
            list.ignored += 1
        }
    }
    Ok(())
}

// WinGet prints Name, ID, Version, Source, Pin type and optional Gated
// version. Accept only rules for the community source and never reconstruct
// truncated identifiers. Existing external gates are kept until an explicit
// removal. The pin types stay in the CLI's own display format.
fn apply_pins(packages: &mut [Record], text: &str, source: &str) -> bool {
    let mut lines = text.lines();
    let mut previous = "";
    let mut fields = None;
    for line in lines.by_ref() {
        if line.len() >= 8 && line.bytes().all(|c| c == b'-') {
            fields = Some(columns(previous));
            break;
        }
        previous = line;
    }
    let Some(fields) = fields else {
        // With no pins WinGet succeeds and only prints a localized message.
        return true;
    };
    if fields.len() < 4 {
        return false;
    }
    let mut by_id: HashMap<_, _> = packages
        .iter_mut()
        .map(|item| (item.id.to_ascii_lowercase(), item))
        .collect();
    for line in lines {
        let id = cell(line, fields[1], Some(fields[2]));
        let source_and_pin = cell(line, fields[3], None);
        let mut words = source_and_pin.split_whitespace();
        if !words.next().is_some_and(|s| s.eq_ignore_ascii_case(source)) {
            continue;
        }
        let pin = words.collect::<Vec<_>>().join(" ");
        if !pin.is_empty()
            && let Some(item) = by_id.get_mut(&id.to_ascii_lowercase())
        {
            item.pin = Some(pin);
            item.available = None;
        }
    }
    true
}

fn inventory(exe: &Path, source: &str) -> Result<Inventory, String> {
    let stop = AtomicBool::new(false);
    let version = read(exe, source, &["--version"], &stop)?.trim().to_owned();
    let mut list = table(&read(exe, source, &["list"], &stop)?, false, source)?;
    if list.ignored > 0
        && let Ok(data) = exported(exe, source, &stop)
    {
        // Keep the conservative table if an older client cannot export.
        let _ = reconcile(&mut list, &data, source);
    }
    // The ordinary list reports updates even for pinned packages. Ask
    // WinGet separately for the set it considers eligible for upgrades.
    let updates = read(exe, source, &["list", "--upgrade-available"], &stop)
        .and_then(|v| table(&v, true, source));
    let warning = match updates {
        Ok(changes) => {
            let by_id: HashMap<_, _> = changes
                .packages
                .into_iter()
                .filter(|p| !p.multiple)
                .map(|p| (p.id, p.available))
                .collect();
            for item in &mut list.packages {
                if !item.multiple {
                    item.available = by_id.get(&item.id).cloned().flatten()
                }
            }
            None
        }
        Err(e) => Some(e),
    };
    let supports_pins = !list.packages.is_empty()
        && read(exe, source, &["pin", "list"], &stop)
            .is_ok_and(|raw| apply_pins(&mut list.packages, &raw, source));
    Ok(Inventory {
        version,
        supports_pins,
        packages: list.packages,
        warning,
        ignored: list.ignored,
        checked_at: now(),
        ..Inventory::default()
    })
}

fn search(exe: &Path, source: &str, query: &str) -> Result<Inventory, String> {
    let term = query.trim();
    if term.is_empty()
        || term.starts_with('-')
        || term.chars().count() > 160
        || query.chars().any(char::is_control)
    {
        return Err("Enter a WinGet name or ID (1–160 characters, no leading dash)".into());
    }
    let raw = read(
        exe,
        source,
        &["search", "--query", term, "--count", "200"],
        &AtomicBool::new(false),
    )?;
    let mut result = table(&raw, false, source)?;
    result.limited = result.packages.len() + result.ignored >= 200
        || raw.lines().any(|l| l.starts_with('<') && l.ends_with('>'));
    Ok(result)
}

fn show(exe: &Path, source: &str, id: &str, stop: &AtomicBool) -> Result<String, String> {
    if !valid_id(id) {
        return Err("Invalid WinGet ID".into());
    }
    read(exe, source, &["show", "--id", id, "--exact"], stop)
}

fn arguments<'a>(action: Action, id: &'a str, source: &'a str) -> Result<Vec<&'a str>, String> {
    if !valid_name(source) {
        return Err("Invalid WinGet source".into());
    }
    if action == Action::Sync {
        return Ok(vec![
            "source",
            "update",
            "--name",
            source,
            "--disable-interactivity",
        ]);
    }
    if !valid_id(id) {
        return Err("Invalid WinGet ID".into());
    }
    let mut args = match action {
        Action::Install => vec!["install"],
        Action::Upgrade => vec!["upgrade"],
        Action::Uninstall => vec!["uninstall"],
        Action::Pin => vec!["pin", "add"],
        Action::Unpin => vec!["pin", "remove"],
        Action::Sync => unreachable!(),
    };
    args.extend([
        "--id",
        id,
        "--exact",
        "--source",
        source,
        "--disable-interactivity",
    ]);
    if action == Action::Pin {
        args.push("--blocking")
    }
    if action == Action::Install {
        args.push("--no-upgrade")
    }
    if matches!(action, Action::Install | Action::Upgrade) {
        args.extend([
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
        ])
    }
    Ok(args)
}

struct Installer<'a> {
    version: &'a str,
    url: &'a str,
    hash: &'a str,
}

fn installer<'a>(detail: &'a str, id: &str) -> Option<Installer<'a>> {
    let mut lines = detail
        .lines()
        .skip_while(|line| !line.contains(&format!("[{id}]")));
    lines.next()?;
    let field = |s: &'a str| s.split_once([':', '：']).map(|(_, v)| v.trim());
    let version = field(lines.next()?)?;
    if !valid_name(version)
        || version.eq_ignore_ascii_case("unknown")
        || id.len() + version.len() > 175
    {
        return None;
    }
    let mut previous = "";
    let mut found = None;
    for line in lines {
        if line.to_ascii_lowercase().contains("sha256")
            && let Some(hash) = field(line)
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            if found.is_some() {
                return None;
            }
            let url = field(previous)?;
            let parsed = crate::web_address(url)?;
            if !url.starts_with("https://")
                || parsed.query().is_some()
                || parsed.fragment().is_some()
                || url.chars().any(char::is_whitespace)
            {
                return None;
            }
            found = Some(Installer { version, url, hash });
        }
        previous = line;
    }
    found
}

/// WinGet checks <temp>/WinGet/<id>.<version>/<sha256> before it
/// downloads. Keep this directory private to this child and let WinGet
/// decide whether the file still matches its own installer selection.
fn stage(
    env: &Environment,
    source: &str,
    id: &str,
    settings: &Settings,
    stop: &AtomicBool,
    emit: &mut dyn FnMut(Event),
) -> Result<tempfile::TempDir, String> {
    let detail = show(executable(env)?, source, id, stop)?;
    let entry =
        installer(&detail, id).ok_or("Cannot identify a unique public installer and SHA-256")?;
    let checksum = format!("sha256:{}", entry.hash.to_ascii_lowercase());
    let mirror = ghproxy::mirror(settings, entry.url, &checksum);
    if mirror.is_none() && !mdm::enabled(env, settings) {
        return Err("Installer URL is not eligible for GHProxy".into());
    }
    let url = mirror.as_deref().unwrap_or(entry.url);
    let route = if mirror.is_some() {
        "GHProxy"
    } else if settings.ghproxy_enabled {
        "Direct (GHProxy not applicable)"
    } else {
        "Direct (GHProxy off)"
    };
    let temp = tempfile::Builder::new()
        .prefix("pilot-winget-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let dir = temp
        .path()
        .join("WinGet")
        .join(format!("{id}.{}", entry.version));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(entry.hash);
    emit(Event::Log(format!(
        "{route} · {} · {id} {}",
        ghproxy::origin(url),
        entry.version
    )));
    mdm::fetch_verified(
        env,
        settings,
        mdm::Source {
            url: entry.url,
            mirror: mirror.as_deref(),
        },
        &file,
        &checksum,
        stop,
        emit,
    )?;
    process::checked(stop)?;
    emit(Event::Log(format!(
        "{route} · SHA-256 verified · staged for WinGet"
    )));
    Ok(temp)
}

pub(crate) fn run(
    env: &Environment,
    action: Action,
    id: &str,
    settings: &Settings,
    stop: &AtomicBool,
    emit: &mut dyn FnMut(Event),
) -> Result<(), String> {
    let exe = executable(env)?;
    let source = sources::resolve(
        exe,
        settings.manager_sources.get(&super::ManagerId::Winget),
        stop,
    )?;
    let args = arguments(action, id, source)?;
    let mut cmd = Command::new(exe);
    cmd.args(&args);
    let mdm = mdm::enabled(env, settings);
    let staging = if (settings.ghproxy_enabled || mdm)
        && matches!(action, Action::Install | Action::Upgrade)
    {
        match stage(env, source, id, settings, stop, emit) {
            Ok(dir) => Some(dir),
            Err(e) => {
                process::checked(stop)?;
                if settings.backend == Backend::Mdm {
                    return Err(e);
                }
                let from = if mdm { "MDM" } else { "GHProxy" };
                emit(Event::Log(format!("{from} → WinGet · {e}")));
                None
            }
        }
    } else {
        None
    };
    if let Some(temp) = &staging {
        cmd.env("TMP", temp.path()).env("TEMP", temp.path());
    } else if matches!(action, Action::Install | Action::Upgrade) {
        emit(Event::Log("Downloader · WinGet".into()));
    }
    process::checked(stop)?;
    emit(Event::Executing);
    emit(Event::Log(format!("> winget {}", args.join(" "))));
    let status = process::monitor(
        cmd,
        stop,
        None,
        |s, err| {
            let s = clean(s);
            let text = s.trim().chars().take(2048).collect::<String>();
            if !text.is_empty() {
                emit(Event::Log(if err {
                    format!("[stderr] {text}")
                } else {
                    text
                }))
            }
        },
        || {},
    )?;
    if !status.success() {
        return Err(exit_error(status));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_tables_keep_full_ids_and_skip_ambiguous_rows() {
        let zh = "名称             ID                      版本     可用\n---------------------------------------------------------\n\
                示例工具         Vendor.Tool             1.0      2.0\n\
                Git              Git.Git                 2.52     2.53\n\
                另一软件         Vendor.Trunca…          3.0      4.0\n\
                Git (x86)        Git.Git                 2.49     2.53\n\
                有可更新的 2 个程序。\n以下程序需手动更新:\n名称             ID                      版本     可用\n---------------------------------------------------------\n\
                手动             Hidden.Package          1.0      2.0\n";
        let out = table(zh, true, DEFAULT).unwrap();
        assert_eq!(out.packages.len(), 2, "{out:?}");
        assert_eq!(out.packages[0].id, "Vendor.Tool");
        assert_eq!(out.packages[0].name, "示例工具");
        assert_eq!(out.packages[0].version, "1.0");
        assert_eq!(out.packages[0].available.as_deref(), Some("2.0"));
        assert!(out.packages[1].multiple);
        assert_eq!(out.packages[1].installations.len(), 2);
        assert_eq!(
            out.packages[1].installations[1].arch.as_deref(),
            Some("x86")
        );
        assert!(out.packages[1].available.is_none());
        let en = "Name                 Id                      Version  Match\n----------------------------------------------------------\n\
                Visual Studio Code   Microsoft.VSCode        1.101.0  Tag: editor\n\
                Unknown              Bad…                    1.0\n";
        let out = table(en, false, DEFAULT).unwrap();
        assert_eq!(out.ignored, 1);
        assert_eq!(out.packages[0].id, "Microsoft.VSCode");
        assert_eq!(out.packages[0].name, "Visual Studio Code");
        assert_eq!(out.packages[0].version, "1.101.0");
        assert!(out.packages[0].available.is_none());
        assert!(
            table("No upgrades available.", true, DEFAULT)
                .unwrap()
                .packages
                .is_empty()
        );
        assert!(table("Connection failed", false, DEFAULT).is_err());
        assert_eq!(clean("  ▒▒ 1.0 MB \r\u{1b}[31mFoo\u{1b}[0m"), "Foo");
    }

    #[test]
    fn exact_actions_are_scoped_to_returned_community_ids() {
        for id in [
            "",
            "--all",
            "tool",
            "Git.Git --force",
            "..\\bad",
            "--source.x",
            "x.y&calc",
            "x..y",
            "a.b\r\n",
        ] {
            assert!(arguments(Action::Install, id, DEFAULT).is_err(), "{id}");
        }
        let id = "Microsoft.VCRedist.2015+.x64";
        let args = arguments(Action::Install, id, DEFAULT).unwrap();
        assert_eq!(
            &args[..6],
            &["install", "--id", id, "--exact", "--source", "winget"]
        );
        assert!(args.contains(&"--no-upgrade"));
        assert!(
            !arguments(Action::Uninstall, id, DEFAULT)
                .unwrap()
                .contains(&"--accept-package-agreements")
        );
        let mut index = Index::default();
        let req = Change::Install { id: id.into() }.on(crate::ManagerId::Winget);
        assert!(index.authorize(&req).is_err());
        let mut pkg = Record {
            id: id.to_owned(),
            name: "Example".into(),
            version: "1.0".into(),
            multiple: false,
            pin: None,
            available: None,
            ..Record::default()
        };
        index.remember(&Inventory {
            packages: vec![pkg.clone()],
            ..Default::default()
        });
        index.authorize(&req).unwrap();
        let upgrade = Change::Update { id: id.into() }.on(crate::ManagerId::Winget);
        assert!(index.authorize(&upgrade).is_err());
        pkg.available = Some("2".into());
        let mut state = Inventory {
            version: "1".into(),
            packages: vec![pkg],
            ignored: 0,
            warning: None,
            checked_at: 0,
            supports_pins: true,
            ..Inventory::default()
        };
        index.update(&state);
        assert!(index.authorize(&req).is_err());
        index.authorize(&upgrade).unwrap();
        // Different casing in a search response must not re-enable install on
        // an already managed package. Mutations use the original exact ID.
        let alias = id.to_ascii_lowercase();
        index.remember(&Inventory {
            packages: vec![Record {
                id: alias.clone(),
                ..state.packages[0].clone()
            }],
            ..Default::default()
        });
        assert!(
            index
                .authorize(&Change::Install { id: alias.clone() }.on(crate::ManagerId::Winget))
                .is_err()
        );
        assert!(
            index
                .authorize(&Change::Update { id: alias }.on(crate::ManagerId::Winget))
                .is_err()
        );
        state.packages[0].multiple = true;
        index.update(&state);
        assert!(index.authorize(&upgrade).is_err());
        assert!(
            index
                .authorize(&Change::Uninstall { id: id.into() }.on(crate::ManagerId::Winget))
                .is_err()
        );
    }

    #[test]
    fn community_pins_are_scoped_and_never_bypassed_by_bulk_updates() {
        let text = "Name                 Id                      Version  Source      Pin type   Gated version\n----------------------------------------------------------------------------------------------\n\
                    Utility              Vendor.Tool             1.0      winget      Blocking\n\
                    Other                Vendor.Other            1.0      private     Pinning\n\
                    Gate                 Vendor.Gated            2.1      winget      Gating     2.1.*\n";
        let mut packages = table(text, false, DEFAULT).unwrap().packages;
        for p in &mut packages {
            p.available = Some("3.0".into());
        }
        assert!(apply_pins(&mut packages, text, DEFAULT));
        assert_eq!(packages[0].pin.as_deref(), Some("Blocking"));
        assert_eq!(packages[0].available, None);
        assert_eq!(packages[1].pin, None);
        assert_eq!(packages[1].available.as_deref(), Some("3.0"));
        assert_eq!(packages[2].pin.as_deref(), Some("Gating 2.1.*"));
        let mut index = Index::default();
        let mut state = Inventory {
            version: "1".into(),
            packages,
            checked_at: 0,
            supports_pins: true,
            ignored: 0,
            warning: None,
            ..Inventory::default()
        };
        index.update(&state);
        let id = "Vendor.Tool".to_owned();
        let pin = Change::Hold { id: id.clone() }.on(crate::ManagerId::Winget);
        let release = Change::Unhold { id: id.clone() }.on(crate::ManagerId::Winget);
        assert!(index.authorize(&pin).is_err());
        index.authorize(&release).unwrap();
        assert!(
            index
                .authorize(&Change::Update { id: id.clone() }.on(crate::ManagerId::Winget))
                .is_err()
        );
        assert_eq!(
            arguments(Action::Pin, &id, DEFAULT).unwrap(),
            [
                "pin",
                "add",
                "--id",
                &id,
                "--exact",
                "--source",
                "winget",
                "--disable-interactivity",
                "--blocking"
            ]
        );
        assert_eq!(
            arguments(Action::Unpin, &id, DEFAULT).unwrap(),
            [
                "pin",
                "remove",
                "--id",
                &id,
                "--exact",
                "--source",
                "winget",
                "--disable-interactivity"
            ]
        );
        state.packages[0].pin = None;
        index.update(&state);
        index.authorize(&pin).unwrap();
        assert!(index.authorize(&release).is_err());
        state.supports_pins = false;
        index.update(&state);
        assert!(index.authorize(&pin).is_err());
    }

    #[test]
    fn legacy_exports_restore_long_identifiers_without_promoting_local_entries() {
        let mut list=table("Name                 Id                      Version\n------------------------------------------------------------\nGit                  Git.Git                 2.50\nLocal helper         Local.Helper            1.0\nLocal MSI            ARP\\Machine\\x64\\…       1.0\nLong                 Long.IdThatDoesNotFi…   2.0\n", false, DEFAULT).unwrap();
        assert_eq!(list.packages.len(), 2);
        assert_eq!(list.ignored, 2);
        let data = serde_json::json!({"Sources":[
            {"SourceDetails":{"Name":"msstore"},"Packages":[{"PackageIdentifier":"Extra.Tool","Version":"1"}]},
            {"SourceDetails":{"Name":"winget"},"Packages":[{"PackageIdentifier":"Git.Git","Version":"2.50"},{"PackageIdentifier":"Long.IdThatDoesNotFitInTheColumn","Version":"2.0"}]}]});
        reconcile(&mut list, &data, DEFAULT).unwrap();
        assert_eq!(list.packages.len(), 2);
        assert_eq!(list.ignored, 0);
        assert_eq!(list.packages[0].name, "Git");
        assert_eq!(list.packages[1].id, "Long.IdThatDoesNotFitInTheColumn");
        assert!(list.packages.iter().all(|p| p.available.is_none()))
    }
    #[cfg(unix)]
    #[test]
    fn direct_mdm_staging_verifies_bytes_and_respects_policy_and_cancellation() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let mut env = Environment::at(temp.path());
        env.windows = true;
        let shim = |name: &str, commands: &str| {
            let path = temp.path().join(name);
            fs::write(&path, format!("#!/bin/sh\nset -eu\n{commands}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
            path
        };
        let winget = shim(
            "winget",
            r#"
hash=9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08
if [ "$1" = show ]; then
  printf 'Tool [Org.Tool]\nVersion: 1.0\nURL: https://vendor.invalid/tool.zip\nInstaller SHA256: %s\n' "$hash"
elif [ -f "${TMP:-}/WinGet/Org.Tool.1.0/$hash" ]; then
  test "$(cat "$TMP/WinGet/Org.Tool.1.0/$hash")" = test
  echo staged
else
  echo native
fi
"#,
        );
        env.tools.insert(crate::ManagerId::Winget, winget);
        env.mdm = Some(shim(
            "mdm",
            r#"
test "$3" = "https://vendor.invalid/tool.zip"
printf 'test' > "$5"
"#,
        ));
        let invoke = |env: &Environment, backend: Backend, cancelled: bool| {
            let mut logs = Vec::new();
            let result = run(
                env,
                Action::Install,
                "Org.Tool",
                &Settings {
                    backend,
                    ..Settings::default()
                },
                &AtomicBool::new(cancelled),
                &mut |event| {
                    if let Event::Log(line) = event {
                        logs.push(line);
                    }
                },
            );
            (result, logs.join("\n"))
        };
        let (result, logs) = invoke(&env, Backend::Auto, false);
        result.unwrap();
        assert!(
            logs.contains("Downloader · MDM CLI")
                && logs.contains("SHA-256 verified")
                && logs.ends_with("staged"),
            "{logs}"
        );
        let (result, logs) = invoke(&env, Backend::Native, false);
        result.unwrap();
        assert!(!logs.contains("MDM") && logs.ends_with("native"), "{logs}");
        env.mdm = Some(shim("bad", r#"printf 'bad' > "$5""#));
        let (result, logs) = invoke(&env, Backend::Auto, false);
        result.unwrap();
        assert!(
            logs.contains("MDM → WinGet · Checksum mismatch") && logs.ends_with("native"),
            "{logs}"
        );
        let (result, logs) = invoke(&env, Backend::Mdm, false);
        assert!(result.unwrap_err().contains("Checksum mismatch") && !logs.contains("> winget"));
        let (result, logs) = invoke(&env, Backend::Auto, true);
        assert_eq!(result.unwrap_err(), "Cancelled");
        assert!(!logs.contains("> winget"));
    }

    #[test]
    fn parse_installer_requires_an_exact_package_and_checksum_pair() {
        let url = "https://github.com/owner/tool/releases/download/v2/installer.zip";
        for label in ["Version: 2.0", "版本： 2.0"] {
            let text = format!(
                "Found Tool [Org.Tool]\n{label}\nPublisher: org\nInstaller:\n  Installer Url: {url}\n  Installer SHA256: {}\n",
                "F".repeat(64)
            );
            let result = installer(&text, "Org.Tool").unwrap();
            assert_eq!(result.version, "2.0");
            assert_eq!(result.url, url);
            assert!(installer(&text, "Another.Tool").is_none());
            assert!(installer(&text.replace("2.0", "..\\tool"), "Org.Tool").is_none());
            assert!(installer(&text.replace("FFF", "F"), "Org.Tool").is_none());
            let direct = "https://downloads.example.org/tool.exe";
            assert_eq!(
                installer(&text.replace(url, direct), "Org.Tool")
                    .unwrap()
                    .url,
                direct
            );
            for invalid in [
                "unknown",
                "http://example.org/a",
                "https://test@host.invalid/file",
                "https://example.org/file?token=secret",
                "https://example.org/a#private",
                "https://example.org/a b",
            ] {
                assert!(installer(&text.replace(url, invalid), "Org.Tool").is_none());
            }
            assert!(installer(&format!("{text}{text}"), "Org.Tool").is_none());
        }
    }
}
