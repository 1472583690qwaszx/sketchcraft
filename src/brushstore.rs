//! Persistence for the user's brush library (`brushes.json`).
//!
//! Built-in presets are rebuilt from [`crate::brush::default_presets`] on every start, so the
//! file only records what the user changed:
//!
//! - `user`: presets that were imported (`.skbrushes` / `.abr` / `.sut` / `.gbr`), created from
//!   scratch, duplicated, or renamed away from a built-in. Imported stamp images are stored as
//!   base64-encoded 8-bit coverage maps.
//! - `overrides`: built-in presets whose parameters were tweaked (matched by name).
//! - `deleted`: built-in presets the user removed.
//!
//! The file lives in the per-user data directory next to `settings.json` (see [`crate::store`]).

use crate::brush::{default_presets, BrushParams, BrushPreset, StampTex};
use crate::store;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

/// Current on-disk schema version.
pub const BRUSH_STORE_VERSION: u32 = 1;

/// Hard cap on stored user presets (matches the runtime library limit).
pub const MAX_STORED_USER: usize = 250;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StoredStamp {
    pub w: usize,
    pub h: usize,
    /// Base64 of `w * h` coverage bytes (row-major).
    pub data: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StoredPreset {
    pub name: String,
    #[serde(default)]
    pub group: String,
    pub params: BrushParams,
    #[serde(default)]
    pub stamp: Option<StoredStamp>,
    /// 导入来源标识（XML 原始笔刷名）；旧数据为空。
    #[serde(default)]
    pub source_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Override {
    pub name: String,
    pub params: BrushParams,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BrushStore {
    pub version: u32,
    pub user: Vec<StoredPreset>,
    pub overrides: Vec<Override>,
    pub deleted: Vec<String>,
}

impl Default for BrushStore {
    fn default() -> Self {
        Self {
            version: BRUSH_STORE_VERSION,
            user: Vec::new(),
            overrides: Vec::new(),
            deleted: Vec::new(),
        }
    }
}

/// True when nothing has been customised (fresh install / empty store).
impl BrushStore {
    pub fn is_empty(&self) -> bool {
        self.user.is_empty() && self.overrides.is_empty() && self.deleted.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Minimal base64 (standard alphabet, padded) — avoids another dependency.
// ---------------------------------------------------------------------------

const B64_ENC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    let mut i = 0;
    while i + 3 <= data.len() {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8) | data[i + 2] as u32;
        out.push(B64_ENC[((n >> 18) & 63) as usize] as char);
        out.push(B64_ENC[((n >> 12) & 63) as usize] as char);
        out.push(B64_ENC[((n >> 6) & 63) as usize] as char);
        out.push(B64_ENC[(n & 63) as usize] as char);
        i += 3;
    }
    let rem = data.len() - i;
    if rem == 1 {
        let n = (data[i] as u32) << 16;
        out.push(B64_ENC[((n >> 18) & 63) as usize] as char);
        out.push(B64_ENC[((n >> 12) & 63) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8);
        out.push(B64_ENC[((n >> 18) & 63) as usize] as char);
        out.push(B64_ENC[((n >> 12) & 63) as usize] as char);
        out.push(B64_ENC[((n >> 6) & 63) as usize] as char);
        out.push('=');
    }
    out
}

fn b64_val(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some((c - b'A') as u32),
        b'a'..=b'z' => Some((c - b'a' + 26) as u32),
        b'0'..=b'9' => Some((c - b'0' + 52) as u32),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

pub fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buf = [0u32; 4];
    let mut n = 0usize;
    for &c in text.as_bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        let v = b64_val(c)?;
        buf[n] = v;
        n += 1;
        if n == 4 {
            let x = (buf[0] << 18) | (buf[1] << 12) | (buf[2] << 6) | buf[3];
            out.push(((x >> 16) & 255) as u8);
            out.push(((x >> 8) & 255) as u8);
            out.push((x & 255) as u8);
            n = 0;
        }
    }
    match n {
        0 => {}
        1 => return None,
        2 => {
            let x = (buf[0] << 18) | (buf[1] << 12);
            out.push(((x >> 16) & 255) as u8);
        }
        3 => {
            let x = (buf[0] << 18) | (buf[1] << 12) | (buf[2] << 6);
            out.push(((x >> 16) & 255) as u8);
            out.push(((x >> 8) & 255) as u8);
        }
        _ => unreachable!(),
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// Capture / apply
// ---------------------------------------------------------------------------

fn stamp_to_stored(t: &Arc<StampTex>) -> StoredStamp {
    StoredStamp { w: t.w, h: t.h, data: b64_encode(&t.data) }
}

fn stamp_from_stored(s: &StoredStamp) -> Option<Arc<StampTex>> {
    if s.w == 0 || s.h == 0 || s.w > 4096 || s.h > 4096 {
        return None;
    }
    let data = b64_decode(&s.data)?;
    if data.len() != s.w.saturating_mul(s.h) {
        return None;
    }
    Some(Arc::new(StampTex::from_coverage(s.w, s.h, data)))
}

fn stored_from_preset(p: &BrushPreset) -> StoredPreset {
    StoredPreset {
        name: p.name.clone(),
        group: p.group.clone(),
        params: p.params,
        stamp: p.stamp.as_ref().map(stamp_to_stored),
        source_id: p.source_id.clone(),
    }
}

/// Snapshot the current runtime library into the compact on-disk form.
pub fn capture(presets: &[BrushPreset]) -> BrushStore {
    let defaults = default_presets();
    let mut st = BrushStore::default();
    for p in presets {
        if st.user.len() >= MAX_STORED_USER && !p.builtin {
            continue;
        }
        if !p.builtin {
            st.user.push(stored_from_preset(p));
        } else if let Some(d) = defaults.iter().find(|d| d.name == p.name) {
            if p.params != d.params {
                st.overrides.push(Override { name: p.name.clone(), params: p.params });
            }
        } else {
            // A built-in preset was renamed: keep it as a regular user preset so nothing is lost.
            st.user.push(stored_from_preset(p));
        }
    }
    for d in &defaults {
        if !presets.iter().any(|p| p.name == d.name) {
            st.deleted.push(d.name.clone());
        }
    }
    st
}

/// Merge a stored library into `presets` (which should be freshly built from the defaults).
/// Returns the number of user presets restored.
pub fn apply(store: &BrushStore, presets: &mut Vec<BrushPreset>) -> usize {
    if store.version > BRUSH_STORE_VERSION {
        return 0;
    }
    // Drop any existing user presets so applying twice never duplicates.
    presets.retain(|p| p.builtin);
    // Remove deleted built-ins.
    presets.retain(|p| !store.deleted.iter().any(|n| n == &p.name));
    // Apply parameter overrides to built-ins.
    for o in &store.overrides {
        if let Some(p) = presets.iter_mut().find(|p| p.builtin && p.name == o.name) {
            p.params = o.params.clamped();
        }
    }
    // Append user presets in their saved order, de-duplicating names defensively.
    let mut restored = 0usize;
    for u in &store.user {
        if presets.len() >= 256 || restored >= MAX_STORED_USER {
            break;
        }
        let mut name = u.name.clone();
        if name.is_empty() {
            name = "导入画笔".to_string();
        }
        let base = name.clone();
        let mut k = 2;
        while presets.iter().any(|p| p.name == name) {
            name = format!("{} ({})", base, k);
            k += 1;
        }
        let group = if u.group.is_empty() { crate::brush::IMPORTED_GROUP.to_string() } else { u.group.clone() };
        let mut p = BrushPreset::new(&name, &group, u.params);
        p.builtin = false;
        p.stamp = u.stamp.as_ref().and_then(stamp_from_stored);
        p.source_id = u.source_id.clone();
        presets.push(p);
        restored += 1;
    }
    restored
}

// ---------------------------------------------------------------------------
// File I/O
// ---------------------------------------------------------------------------

pub fn load() -> BrushStore {
    store::brushes_path().and_then(|p| load_from(&p)).unwrap_or_default()
}

pub fn load_from(path: &Path) -> Option<BrushStore> {
    let text = std::fs::read_to_string(path).ok()?;
    let st = serde_json::from_str::<BrushStore>(&text).ok()?;
    Some(st)
}

pub fn save(presets: &[BrushPreset]) -> bool {
    let Some(path) = store::brushes_path() else { return false };
    save_to(presets, &path)
}

pub fn save_json(json: &str) -> bool {
    let Some(path) = store::brushes_path() else { return false };
    write_atomic(&path, json)
}

fn write_atomic(path: &Path, json: &str) -> bool {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json).is_err() {
        return false;
    }
    std::fs::rename(&tmp, path).is_ok()
}

pub fn save_to(presets: &[BrushPreset], path: &Path) -> bool {
    let st = capture(presets);
    let Ok(json) = serde_json::to_string(&st) else { return false };
    write_atomic(path, &json)
}

/// JSON snapshot for change detection (the auto-save compares this string before writing).
pub fn snapshot_json(presets: &[BrushPreset]) -> String {
    serde_json::to_string(&capture(presets)).unwrap_or_default()
}
