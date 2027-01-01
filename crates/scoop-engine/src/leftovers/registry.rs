//! Typed backups preserve value names, the default value, raw bytes and
//! subkeys. A startup match authorizes exactly one value, never the Run key.
use super::{Hive, Key, Stamp, changed, invalid};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io};
use winreg::{RegKey, RegValue, enums::*};

pub(super) const LIMIT: u64 = 24 * 1024 * 1024;
const MAX_RAW: u64 = 4 * 1024 * 1024;
const MAX_ENTRIES: u64 = 8192;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    values: BTreeMap<String, (u8, Vec<u8>)>,
    subkeys: BTreeMap<String, Node>,
}

fn value_type(id: u8) -> io::Result<RegType> {
    Ok(match id {
        0 => REG_NONE,
        1 => REG_SZ,
        2 => REG_EXPAND_SZ,
        3 => REG_BINARY,
        4 => REG_DWORD,
        5 => REG_DWORD_BIG_ENDIAN,
        7 => REG_MULTI_SZ,
        11 => REG_QWORD,
        // No registry links, hardware resource descriptors or private types.
        _ => return Err(invalid()),
    })
}

fn child(key: &RegKey, part: &str, flags: u32) -> io::Result<RegKey> {
    if part.is_empty() || part.contains(['\\', '\0']) {
        return Err(invalid());
    }
    let k = key.open_subkey_with_options_flags(part, REG_OPTION_OPEN_LINK, flags)?;
    match k.get_raw_value("SymbolicLinkValue") {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
        Ok(_) => return Err(invalid()),
    }
    Ok(k)
}
fn open(scope: Hive, path: &str, write: bool) -> io::Result<RegKey> {
    let mut current = scope.handle();
    let mut parts = path.split('\\').peekable();
    while let Some(part) = parts.next() {
        let extra = if write && parts.peek().is_none() {
            KEY_WRITE
        } else {
            0
        };
        current = child(&current, part, KEY_READ | scope.view() | extra)?;
    }
    Ok(current)
}

fn collect(k: &RegKey, depth: usize, bytes: &mut u64, entries: &mut u64) -> io::Result<Node> {
    let info = k.query_info()?;
    *entries += 1 + u64::from(info.values);
    if *entries > MAX_ENTRIES
        || u64::from(info.sub_keys) > MAX_ENTRIES
        || u64::from(info.max_value_len) > MAX_RAW
        || depth > 24
    {
        return Err(invalid());
    }
    let mut node = Node::default();
    for v in k.enum_values() {
        let (name, val) = v?;
        *bytes += val.bytes.len() as u64 + name.len() as u64;
        if *bytes > MAX_RAW || name.contains('\0') {
            return Err(invalid());
        }
        let kind = val.vtype as u8;
        value_type(kind)?;
        node.values.insert(name, (kind, val.bytes.into_owned()));
    }
    for part in k.enum_keys() {
        let part = part?;
        let sub = child(k, &part, KEY_READ)?;
        let data = collect(&sub, depth + 1, bytes, entries)?;
        node.subkeys.insert(part, data);
    }
    if node.values.len() != info.values as usize || node.subkeys.len() != info.sub_keys as usize {
        return Err(changed());
    }
    Ok(node)
}

pub(super) fn signature(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub(super) fn snapshot(hive: Hive, key: &Key) -> io::Result<(Stamp, Vec<u8>)> {
    if !key.valid() {
        return Err(invalid());
    }
    let current = open(hive, &key.path(), false)?;
    let (mut bytes, mut entries) = (0, 0);
    let node = if let Key::Startup(name) = key {
        let val = current.get_raw_value(name)?;
        if !matches!(val.vtype, REG_SZ | REG_EXPAND_SZ) {
            return Err(invalid());
        }
        entries = 1;
        bytes = val.bytes.len() as u64;
        Node {
            values: BTreeMap::from([(name.clone(), (val.vtype as u8, val.bytes.into_owned()))]),
            ..Default::default()
        }
    } else {
        collect(&current, 0, &mut bytes, &mut entries)?
    };
    let data = serde_json::to_vec(&node)?;
    if data.len() as u64 > LIMIT {
        return Err(invalid());
    }
    Ok((
        Stamp {
            signature: signature(&data),
            bytes,
            entries,
        },
        data,
    ))
}

pub(super) fn remove(hive: Hive, key: &Key, expected: &Stamp) -> io::Result<()> {
    if snapshot(hive, key)?.0 != *expected {
        return Err(changed());
    }
    let path = key.path();
    if let Key::Startup(name) = key {
        return open(hive, &path, true)?.delete_value(name);
    }
    let (base, leaf) = path.rsplit_once('\\').ok_or_else(invalid)?;
    let parent = open(hive, base, true)?;
    parent.delete_subkey_all(leaf)
}

fn put(k: &RegKey, name: &str, value: &(u8, Vec<u8>)) -> io::Result<()> {
    if name.contains('\0') {
        return Err(invalid());
    }
    k.set_raw_value(
        name,
        &RegValue {
            vtype: value_type(value.0)?,
            bytes: value.1.as_slice().into(),
        },
    )
}

fn restore_new(k: &RegKey, name: &str, node: &Node) -> io::Result<()> {
    if name.is_empty() || name.contains(['\\', '\0']) {
        return Err(invalid());
    }
    let (target, disposition) = k.create_subkey_with_flags(name, KEY_READ | KEY_WRITE)?;
    if disposition != REG_CREATED_NEW_KEY {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    for (name, value) in &node.values {
        put(&target, name, value)?;
    }
    for (part, child) in &node.subkeys {
        restore_new(&target, part, child)?;
    }
    Ok(())
}

pub(super) fn restore(hive: Hive, key: &Key, data: &[u8], stamp: &Stamp) -> io::Result<()> {
    if !key.valid() || signature(data) != stamp.signature {
        return Err(changed());
    }
    let node: Node = serde_json::from_slice(data)?;
    let path = key.path();
    if let Key::Startup(name) = key {
        let parent = open(hive, &path, true)?;
        match parent.get_raw_value(name) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
            _ => return Err(io::ErrorKind::AlreadyExists.into()),
        }
        let value = node.values.get(name).ok_or_else(invalid)?;
        if !matches!(value.0, 1 | 2) || node.values.len() != 1 || !node.subkeys.is_empty() {
            return Err(invalid());
        }
        put(&parent, name, value)?;
    } else {
        let (base, part) = path.rsplit_once('\\').ok_or_else(invalid)?;
        restore_new(&open(hive, base, true)?, part, &node)?;
    }
    if snapshot(hive, key)?.0 != *stamp {
        return Err(changed());
    }
    Ok(())
}
