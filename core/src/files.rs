//! Creating folders and copying, moving and renaming files directly, instead
//! of working through Finder windows.
//!
//! What it never does: overwrite, delete, touch hidden files, app bundles,
//! anything outside the home folder and other disks, or anything in Library
//! except iCloud Drive. A list of files is checked as a whole first, so a
//! name that is taken stops it before the first file moves. Each change
//! leaves a step that reverses it. A change of many files is put to the user
//! before the first one (`Bulk`).
use std::path::{Component, Path, PathBuf};

use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};

use crate::protocol::UndoStep;

/// The user's home folder. Not in a test build of any profile: a test hands
/// in a root of its own (`FakeDesktop::files_root`). A switch on
/// `debug_assertions` was not enough: under `cargo test --release` a test
/// once sorted the real Downloads folder.
pub fn home() -> PathBuf {
    #[cfg(test)]
    panic!("a test asked for the real home folder");
    #[cfg(not(test))]
    match BUILT_FOR {
        Some(only) => PathBuf::from(only),
        None => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()),
    }
}

/// A test copy of the app is built with OXIDIVE_BUILD_FILES_ROOT=<folder in
/// the temporary folder>: this is then the only place its files tool can
/// reach, other disks included. It is part of the program: nothing that is
/// set when the copy runs changes it.
pub const BUILT_FOR: Option<&str> = option_env!("OXIDIVE_BUILD_FILES_ROOT");

/// For tests and test copies: whether this root is a folder of its own in the
/// temporary folder, and no link that leads out of it. Everything else is
/// refused.
pub(crate) fn test_root(root: &Path) -> Result<()> {
    let tmp = std::env::temp_dir().canonicalize()?;
    let real = root.canonicalize()?;
    if root.symlink_metadata()?.is_symlink() || real == tmp || !real.starts_with(&tmp) {
        bail!("a test may only work in a temporary folder of its own, not in {}", root.display());
    }
    Ok(())
}

/// Files one call may change.
const MOST: usize = 500;
/// Files a task may change before the user is asked, over all its calls.
pub const UNASKED: usize = 20;
/// No need to count further than this inside folders.
const COUNTED: usize = 10_000;

/// A change that is about to be made, for the user to see first.
pub struct Bulk {
    /// "new_folder", "copy", "move" or "rename".
    pub op: String,
    /// Files, those inside moved and copied folders included.
    pub files: usize,
    pub from: String,
    pub to: String,
    /// The names of what is changed; a folder is one.
    pub names: Vec<String>,
}

impl Bulk {
    /// "a.pdf, b.pdf and 23 more", in the user's language.
    pub fn some(&self, vi: bool) -> String {
        match (&self.names[..], vi) {
            ([a, b, rest @ ..], true) if !rest.is_empty() => format!("{a}, {b} và {} mục khác", rest.len()),
            _ => brief(&self.names),
        }
    }

    /// "10000+" where the counting ended.
    pub fn count(&self) -> String {
        if self.files >= COUNTED { format!("{COUNTED}+") } else { self.files.to_string() }
    }
}

/// The user's answer to a `Bulk`; None when the task was stopped meanwhile.
pub type Ask<'a> = dyn FnMut(&Bulk) -> Option<bool> + 'a;

/// How many files are in `p`; a file or an empty folder counts as one.
fn weigh(p: &Path, n: &mut usize) {
    let before = *n;
    if p.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
            if *n >= COUNTED {
                return;
            }
            weigh(&e.path(), n);
        }
    }
    if *n == before {
        *n += 1;
    }
}
const LISTED: usize = 200;

pub fn on() -> bool {
    std::env::var("OXIDIVE_FILES").map_or(true, |v| v.trim() != "0")
}


/// One `files` call. `undo` keeps what was changed even when it fails
/// halfway (a disk that fills up).
pub fn run(a: &Value, home: &Path, stopped: &dyn Fn() -> bool, ask: &mut Ask, undo: &mut Vec<UndoStep>) -> Result<(Value, String)> {
    let mut allow = |b: Bulk| match ask(&b) {
        Some(true) => Ok(()),
        Some(false) => Err(anyhow!("the user said no. Nothing was changed. Do not try it another way or in smaller parts")),
        None => Err(anyhow!("stopped. Nothing was changed")),
    };
    if cfg!(test) || BUILT_FOR.is_some() {
        test_root(home)?;
    }
    let home = &home.canonicalize()?;
    let op = a["op"].as_str().unwrap_or("").trim();
    let to = a["to"].as_str().map(str::trim).filter(|t| !t.is_empty());
    let name = a["name"].as_str().map(str::trim).filter(|t| !t.is_empty());
    let given: Vec<&str> = match &a["paths"] {
        Value::String(s) => vec![s.as_str()],
        v => v.as_array().into_iter().flatten().filter_map(Value::as_str).collect(),
    };
    if given.is_empty() {
        bail!("give paths: full paths, ~ is fine");
    }
    if op == "new_folder" {
        if given.len() > MOST {
            bail!("that is {} folders; at most {MOST} in one call", given.len());
        }
        let mut made = Vec::new();
        if name.is_some_and(|n| n.contains('/') || n.starts_with('.')) {
            bail!("name is the new folder's own name, without a slash or a dot in front");
        }
        // With a name, a path may be the folder to make it in.
        let full = |g: &str| -> Result<std::path::PathBuf> {
            let p = expand(g, home)?;
            Ok(match name {
                Some(n) if p.file_name().is_none_or(|f| f.to_string_lossy() != n) => p.join(n),
                _ => p,
            })
        };
        let wanted = given.iter().map(|g| new_place(&full(g)?, home)).collect::<Result<Vec<_>>>()?;
        let new: Vec<String> = wanted.iter().filter(|p| !p.is_dir()).map(|p| show(p, home)).collect();
        if !new.is_empty() {
            allow(Bulk { op: op.into(), files: new.len(), from: String::new(), to: String::new(), names: new })?;
        }
        for p in &wanted {
            if p.is_dir() {
                continue;
            }
            // The folders above it too, each with its own way back.
            let mut missing: Vec<&Path> = p.ancestors().take_while(|q| q.symlink_metadata().is_err()).collect();
            missing.reverse();
            for m in missing {
                std::fs::create_dir(m).map_err(|e| anyhow!("{} was not made: {e}", show(m, home)))?;
                undo.push(UndoStep::RemoveFolder { path: text(m)? });
                made.push(show(m, home));
            }
        }
        let there: Vec<String> = wanted.iter().map(|p| show(p, home)).filter(|p| !made.contains(p)).collect();
        let mut r = json!({"ok": true, "made": made});
        if !there.is_empty() {
            r["already_there"] = json!(there);
        }
        return Ok((r, format!("made {}", brief(&made))));
    }
    let paths = expand_all(&given, home)?;
    match op {
        "list" => {
            let mut out = Vec::new();
            for p in paths.iter().take(5) {
                let p = &allowed(p, home, false)?;
                out.push(list(p, home)?);
            }
            Ok((json!({"ok": true, "folders": out}), String::new()))
        }
        "copy" | "move" | "rename" => {
            if op == "rename" && (paths.len() != 1 || name.is_none()) {
                bail!("rename takes one path and its new name");
            }
            if op == "move" && to.is_none() {
                bail!("give to: the folder to move into");
            }
            if name.is_some() && paths.len() != 1 {
                bail!("name fits one file only; leave it out to keep the names");
            }
            if paths.len() > MOST {
                bail!("that is {} files; at most {MOST} in one call", paths.len());
            }
            let into = match to {
                Some(t) if op != "rename" => {
                    let t = allowed(&expand(t, home)?, home, false).map_err(|e| anyhow!("{e}. Make the folder with new_folder first"))?;
                    if !t.is_dir() {
                        bail!("{} is not a folder; give the new name as name", show(&t, home));
                    }
                    Some(t)
                }
                _ => None,
            };
            // Everything is decided before the first change.
            let mut plan: Vec<(PathBuf, PathBuf)> = Vec::new();
            let mut stay = Vec::new();
            let mut kept_ext = false;
            for p in &paths {
                let from = allowed(p, home, true)?;
                let old = file_name(&from)?;
                let folder = into.clone().unwrap_or(from.parent().unwrap_or(home).to_path_buf());
                if from.is_dir() && folder.starts_with(&from) {
                    bail!("{} cannot go into itself", show(&from, home));
                }
                let new = match name {
                    Some(n) => {
                        let (n, kept) = named(n, &from)?;
                        kept_ext |= kept;
                        n
                    }
                    None => old.clone(),
                };
                let mut dest = folder.join(&new);
                if dest == from {
                    if op == "copy" {
                        dest = free_copy_name(&from);
                    } else {
                        stay.push(show(&from, home));
                        continue;
                    }
                }
                if plan.iter().any(|(_, d)| same_name(d, &dest)) {
                    bail!("two of these files would be called {new}. Nothing was changed; give one of them another name");
                }
                if dest.symlink_metadata().is_ok() && !same_file(&from, &dest) {
                    bail!("{} is there already, and nothing is ever overwritten. Nothing was changed; use another name, or ask the user", show(&dest, home));
                }
                plan.push((from, dest));
            }
            if !plan.is_empty() {
                let mut files = 0;
                // A renamed folder stays where it is, with all that is in it.
                plan.iter().for_each(|(f, _)| if op == "rename" { files += 1 } else { weigh(f, &mut files) });
                let names: Vec<String> = plan.iter().filter_map(|(f, _)| file_name(f).ok()).collect();
                let place = |p: Option<&Path>| p.map(|p| show(p, home)).unwrap_or_default();
                let one = plan.iter().all(|(f, _)| f.parent() == plan[0].0.parent());
                let to = if op == "rename" { plan[0].1.file_name().unwrap_or_default().to_string_lossy().to_string() } else { place(plan[0].1.parent()) };
                let ids: Vec<_> = plan.iter().map(|(f, _)| id(f)).collect();
                allow(Bulk { op: op.into(), files, from: if one { place(plan[0].0.parent()) } else { String::new() }, to, names })?;
                // The user may have taken a while, and worked on these files.
                for ((from, dest), was) in plan.iter().zip(ids) {
                    if id(from) != was || (dest.symlink_metadata().is_ok() && !same_file(from, dest)) {
                        bail!("{} changed while the user was asked. Nothing was changed; look with list again", show(from, home));
                    }
                }
            }
            let mut now = Vec::new();
            for (from, dest) in &plan {
                if stopped() {
                    bail!("stopped after {} of {}", now.len(), plan.len());
                }
                let done = if op == "copy" { copy(from, dest, stopped) } else { shift(from, dest) };
                done.map_err(|e| anyhow!("{} of {} done, then {}: {e}", now.len(), plan.len(), show(from, home)))?;
                undo.push(if op == "copy" {
                    UndoStep::RemoveCopy { path: text(dest)?, stamp: stamp(dest) }
                } else {
                    UndoStep::MoveBack { from: text(from)?, to: text(dest)? }
                });
                now.push(show(dest, home));
            }
            let mut r = json!({"ok": true, "count": now.len(), "now_at": now.iter().take(50).collect::<Vec<_>>()});
            if !stay.is_empty() {
                r["already_there"] = json!(stay);
            }
            if kept_ext {
                r["note"] = json!("the file kept its extension");
            }
            let verb = match op {
                "copy" => "copied",
                "move" => "moved",
                _ => "renamed",
            };
            let was: Vec<String> = plan.iter().map(|(f, _)| show(f, home)).collect();
            Ok((r, format!("{verb} {} to {}", brief(&was), brief(&now))))
        }
        _ => bail!("op is list, new_folder, copy, move or rename. Deleting is done in Finder"),
    }
}

/// Reverse one change. False when what is there now is not what was left:
/// changed since, moved on, or its old place taken.
pub fn undo(step: &UndoStep, home: &Path) -> bool {
    if (cfg!(test) || BUILT_FOR.is_some()) && test_root(home).is_err() {
        return false;
    }
    match step {
        UndoStep::MoveBack { from, to } => {
            let (from, to) = (Path::new(from), Path::new(to));
            (from.symlink_metadata().is_err() || same_file(from, to)) && shift(to, from).is_ok()
        }
        // To the Trash, and only while it is still just the copy.
        UndoStep::RemoveCopy { path, stamp: was } => {
            let p = Path::new(path);
            stamp(p) == *was && trash(p, home).is_ok()
        }
        // Only when empty: remove_dir takes nothing else.
        UndoStep::RemoveFolder { path } => {
            let p = Path::new(path);
            let only_finders = std::fs::read_dir(p).is_ok_and(|d| d.flatten().all(|e| e.file_name() == ".DS_Store"));
            if only_finders {
                let _ = std::fs::remove_file(p.join(".DS_Store"));
            }
            std::fs::remove_dir(p).is_ok()
        }
        _ => false,
    }
}

fn text(p: &Path) -> Result<String> {
    p.to_str().map(str::to_string).ok_or_else(|| anyhow!("this name cannot be read"))
}

fn show(p: &Path, home: &Path) -> String {
    p.strip_prefix(home).map_or_else(|_| p.display().to_string(), |r| format!("~/{}", r.display()))
}

fn brief(names: &[String]) -> String {
    match names {
        [] => "nothing".into(),
        [a] => a.clone(),
        [a, b] => format!("{a}, {b}"),
        [a, b, ..] => format!("{a}, {b} and {} more", names.len() - 2),
    }
}

fn file_name(p: &Path) -> Result<String> {
    p.file_name().and_then(|n| n.to_str()).map(str::to_string).ok_or_else(|| anyhow!("{} has no name to use", p.display()))
}

fn expand(p: &str, home: &Path) -> Result<PathBuf> {
    let p = p.trim();
    let full = match p.strip_prefix('~') {
        Some("") => home.to_path_buf(),
        Some(r) if r.starts_with('/') => home.join(r.trim_start_matches('/')),
        _ => PathBuf::from(p),
    };
    if !full.is_absolute() || full.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        bail!("{p} is not a full path (~ is fine, .. is not)");
    }
    Ok(full)
}

/// `*` in the last part stands for any characters: "~/Downloads/*.pdf".
fn expand_all(given: &[&str], home: &Path) -> Result<Vec<PathBuf>> {
    let mut out: Vec<PathBuf> = Vec::new();
    for g in given {
        let p = expand(g, home)?;
        let last = file_name(&p).unwrap_or_default();
        if last.contains('*') && p.symlink_metadata().is_err() {
            let folder = allowed(p.parent().unwrap_or(home), home, false)?;
            let mut hits: Vec<PathBuf> = std::fs::read_dir(&folder)?.flatten().filter(|e| e.file_name().to_str().is_some_and(|n| !n.starts_with('.') && matches(&last.to_lowercase(), &n.to_lowercase()))).map(|e| e.path()).collect();
            if hits.is_empty() {
                bail!("nothing in {} fits {last}. Nothing was changed", show(&folder, home));
            }
            hits.sort();
            out.extend(hits);
        } else {
            out.push(p);
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    Ok(out)
}

fn matches(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(first) else { return false };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else { return rest.is_empty() };
    for m in middle {
        match rest.find(m) {
            Some(i) => rest = &rest[i + m.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// The place itself, with the links above it followed, when Oxidive may use
/// it. `change`: it is to be moved, renamed or copied itself.
fn allowed(p: &Path, home: &Path, change: bool) -> Result<PathBuf> {
    let gone = || anyhow!("{} does not exist. Look with list first", show(p, home));
    let real = if change {
        // A link is moved as a link; what it points to stays.
        let parent = p.parent().ok_or_else(gone)?.canonicalize().map_err(|_| gone())?;
        let q = parent.join(p.file_name().ok_or_else(gone)?);
        q.symlink_metadata().map_err(|_| gone())?;
        // The name as the disk writes it.
        std::fs::read_dir(&parent).ok().and_then(|d| d.flatten().map(|e| e.path()).find(|e| *e != q && same_name(e, &q) && same_file(e, &q))).unwrap_or(q)
    } else {
        p.canonicalize().map_err(|_| gone())?
    };
    in_bounds(&real, home)?;
    if change {
        let inside = real.strip_prefix(home).map(|r| r.components().count()).unwrap_or(9);
        let own = ["Desktop", "Documents", "Downloads", "Movies", "Music", "Pictures", "Public", "Library", "Applications"];
        if inside == 0 || (inside == 1 && own.contains(&file_name(&real)?.as_str())) || (inside > 1 && real.parent().is_some_and(|q| q == home.join("Library/Mobile Documents"))) {
            bail!("{} is one of the Mac's own folders and stays where it is", show(&real, home));
        }
    }
    Ok(real)
}

/// Where a new folder may be made: its nearest existing parent decides.
fn new_place(p: &Path, home: &Path) -> Result<PathBuf> {
    let there = p.ancestors().find(|q| q.exists()).ok_or_else(|| anyhow!("{} has no place", p.display()))?;
    let full = there.canonicalize()?.join(p.strip_prefix(there)?);
    for c in p.strip_prefix(there)?.components() {
        check_name(c.as_os_str().to_str().unwrap_or(""))?;
    }
    in_bounds(&full, home)?;
    if full.symlink_metadata().is_ok() && !full.is_dir() {
        bail!("{} is a file already", show(&full, home));
    }
    Ok(full)
}

fn in_bounds(p: &Path, home: &Path) -> Result<()> {
    let no = |why: &str| Err(anyhow!("{} is {why}; Oxidive does not touch it", show(p, home)));
    let inside = match (p.strip_prefix(home), p.strip_prefix("/Volumes")) {
        (Ok(r), _) => r.to_path_buf(),
        // A test copy has its own folder and no other disks.
        _ if BUILT_FOR.is_some() => return no("outside this test copy's folder"),
        // /Volumes/<disk>/…: the disk itself is no folder to work with.
        (_, Ok(r)) if r.components().count() > 0 => r.to_path_buf(),
        _ => return no("outside your home folder and other disks"),
    };
    let parts: Vec<String> = inside.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    if parts.iter().any(|c| c.starts_with('.')) {
        return no("hidden");
    }
    if p.starts_with(home) && parts.first().is_some_and(|c| c.eq_ignore_ascii_case("Library")) && !(parts.len() > 2 && parts[1] == "Mobile Documents") {
        return no("in Library, where apps keep their own data");
    }
    const WHOLE: [&str; 6] = [".app", ".photoslibrary", ".musiclibrary", ".tvlibrary", ".bundle", ".framework"];
    if parts.iter().any(|c| WHOLE.iter().any(|w| c.to_lowercase().ends_with(w))) {
        return no("an app or a library, or inside one");
    }
    Ok(())
}

fn check_name(n: &str) -> Result<()> {
    if n.is_empty() || n.starts_with('.') || n.contains(['/', ':', '\0', '\n']) || n.len() > 255 {
        bail!("{n:?} cannot be a name here");
    }
    Ok(())
}

/// The new name, with the old extension when none was given.
fn named(n: &str, from: &Path) -> Result<(String, bool)> {
    check_name(n)?;
    if from.is_dir() {
        return Ok((n.to_string(), false));
    }
    let Some(ext) = from.extension().and_then(|e| e.to_str()) else { return Ok((n.to_string(), false)) };
    // "v1.2" has no extension worth the name; "photo.PNG" has.
    let has = Path::new(n).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext) || (e.len() <= 5 && e.chars().any(char::is_alphabetic) && e.chars().all(|c| c.is_ascii_alphanumeric())));
    Ok(if has { (n.to_string(), false) } else { (format!("{n}.{ext}"), true) })
}

fn free_copy_name(from: &Path) -> PathBuf {
    let ext = from.extension().filter(|_| !from.is_dir()).map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let whole = from.file_name().unwrap_or_default().to_string_lossy().to_string();
    let stem = whole.strip_suffix(&ext).unwrap_or(&whole).to_string();
    (1..).map(|i| from.with_file_name(if i == 1 { format!("{stem} copy{ext}") } else { format!("{stem} copy {i}{ext}") })).find(|p| p.symlink_metadata().is_err()).unwrap_or_default()
}

fn same_name(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    matches!((a.symlink_metadata(), b.symlink_metadata()), (Ok(x), Ok(y)) if x.dev() == y.dev() && x.ino() == y.ino() && same_name(a, b))
}

/// Which file is at this place, if any.
fn id(p: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    p.symlink_metadata().ok().map(|m| (m.dev(), m.ino()))
}

/// Size and time of last change: whether a copy was worked on since. A
/// folder counts what is in it.
fn stamp(p: &Path) -> String {
    fn walk(p: &Path, n: &mut u64, size: &mut u64, last: &mut u128) {
        let Ok(m) = p.symlink_metadata() else { return };
        if p.file_name().is_some_and(|f| f == ".DS_Store") {
            return;
        }
        *n += 1;
        if !m.is_dir() {
            *size += m.len();
            *last = (*last).max(m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos()));
        } else {
            for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
                walk(&e.path(), n, size, last);
            }
        }
    }
    let (mut n, mut size, mut last) = (0, 0, 0);
    walk(p, &mut n, &mut size, &mut last);
    format!("{n}/{size}/{last}")
}

fn list(p: &Path, home: &Path) -> Result<Value> {
    if !p.is_dir() {
        bail!("{} is a file, not a folder", show(p, home));
    }
    let mut all: Vec<(std::time::SystemTime, String)> = std::fs::read_dir(p)
        .map_err(|e| anyhow!("{} cannot be read: {e}", show(p, home)))?
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_str()?.to_string();
            let m = e.metadata().ok()?;
            (!n.starts_with('.')).then(|| (m.modified().unwrap_or(std::time::UNIX_EPOCH), if m.is_dir() { format!("{n}/") } else { n }))
        })
        .collect();
    all.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let count = all.len();
    let mut v = json!({"folder": show(p, home), "count": count, "newest_first": all.into_iter().take(LISTED).map(|(_, n)| n).collect::<Vec<_>>()});
    if count > LISTED {
        v["note"] = json!(format!("only the newest {LISTED} are listed; * works in paths, such as {}/*.pdf", show(p, home)));
    }
    Ok(v)
}

#[cfg(target_os = "macos")]
mod sys {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    unsafe extern "C" {
        fn renamex_np(from: *const std::ffi::c_char, to: *const std::ffi::c_char, flags: u32) -> i32;
        fn clonefile(from: *const std::ffi::c_char, to: *const std::ffi::c_char, flags: u32) -> i32;
    }
    fn two(a: &Path, b: &Path) -> std::io::Result<(CString, CString)> {
        Ok((CString::new(a.as_os_str().as_bytes())?, CString::new(b.as_os_str().as_bytes())?))
    }
    /// Fails when the new name is taken: the system checks and moves in one.
    pub fn rename_new(a: &Path, b: &Path) -> std::io::Result<()> {
        let (a, b) = two(a, b)?;
        const RENAME_EXCL: u32 = 4;
        // SAFETY: two valid C strings that outlive the call.
        if unsafe { renamex_np(a.as_ptr(), b.as_ptr(), RENAME_EXCL) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
    }
    /// A copy at once, on one APFS disk; fails when the name is taken.
    pub fn clone(a: &Path, b: &Path) -> std::io::Result<()> {
        let (a, b) = two(a, b)?;
        const CLONE_NOFOLLOW: u32 = 1;
        // SAFETY: as above.
        if unsafe { clonefile(a.as_ptr(), b.as_ptr(), CLONE_NOFOLLOW) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
    }
}

#[cfg(not(target_os = "macos"))]
mod sys {
    use std::path::Path;
    pub fn rename_new(a: &Path, b: &Path) -> std::io::Result<()> {
        if b.symlink_metadata().is_ok() {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
        std::fs::rename(a, b)
    }
    pub fn clone(_: &Path, _: &Path) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

fn shift(from: &Path, to: &Path) -> Result<()> {
    // Only the case of the letters changes: the "taken" name is its own.
    if from != to && same_file(from, to) {
        return Ok(std::fs::rename(from, to)?);
    }
    sys::rename_new(from, to).map_err(|e| match e.kind() {
        std::io::ErrorKind::CrossesDevices => anyhow!("that is another disk; use copy, which leaves the original where it is"),
        std::io::ErrorKind::AlreadyExists => anyhow!("{} is there already", to.display()),
        _ => anyhow!(e),
    })
}

fn copy(from: &Path, to: &Path, stopped: &dyn Fn() -> bool) -> Result<()> {
    match sys::clone(from, to) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => bail!("{} is there already", to.display()),
        Err(_) => {}
    }
    // Another disk: copied under a name of its own first, so a copy that was
    // cut short is never taken for the file.
    let part = to.with_file_name(format!(".oxidive-{}-{}", std::process::id(), std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos())));
    let mut child = std::process::Command::new("/bin/cp").arg("-Rp").arg(from).arg(&part).stderr(std::process::Stdio::null()).spawn()?;
    let ok = loop {
        if let Some(s) = child.try_wait()? {
            break s.success();
        }
        if stopped() {
            let _ = child.kill();
            let _ = child.wait();
            break false;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let done = if ok { sys::rename_new(&part, to).map_err(|e| anyhow!(e)) } else { Err(anyhow!("the copy did not finish")) };
    if done.is_err() {
        // Only the unfinished part this call made.
        let _ = if part.is_dir() { std::fs::remove_dir_all(&part) } else { std::fs::remove_file(&part) };
    }
    done
}

fn trash(p: &Path, home: &Path) -> Result<()> {
    let bin = home.join(".Trash");
    let name = file_name(p)?;
    let secs = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis());
    sys::rename_new(p, &bin.join(&name)).or_else(|_| sys::rename_new(p, &bin.join(format!("{secs} {name}")))).map_err(|e| anyhow!(e))
}

#[cfg(test)]
mod tests;
