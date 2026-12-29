//! The front app when it is only a helper: some apps start a second process
//! of their own, without a window, that macOS then calls the front app. What
//! the user sees and works in is still the window of the app itself.

use std::path::{Path, PathBuf};

/// A window on screen, front to back: whose it is, its layer, width and height.
pub(super) type Win = (i32, i64, f64, f64);

/// The outermost and the innermost app bundle that a program lies in.
pub(super) fn bundles(exe: &Path) -> Option<(PathBuf, PathBuf)> {
    let apps: Vec<&Path> = exe.ancestors().filter(|p| p.extension().is_some_and(|e| e == "app")).collect();
    Some((apps.last()?.to_path_buf(), apps.first()?.to_path_buf()))
}

/// Whether `helper` is a part of the app that `main` runs: a bundle inside
/// that app's own bundle, with the same identifier. Another app that is only
/// shipped inside it has an identifier of its own.
pub(super) fn part_of(helper: &Path, main: &Path, id: impl Fn(&Path) -> Option<String>) -> bool {
    let (Some((outer, inner)), Some((top, own))) = (bundles(helper), bundles(main)) else { return false };
    outer != inner && top == outer && own == outer && id(&inner).is_some_and(|i| id(&outer) == Some(i))
}

/// The process whose window the user works in: `front`, unless it has no
/// window and the window on top of all others is that of the app it is a
/// part of. With another app's window on top it stays `front`.
pub(super) fn works_in(front: i32, list: &[Win], part_of: impl Fn(i32) -> bool) -> i32 {
    if list.iter().any(|w| w.0 == front && w.2 >= 40.0 && w.3 >= 40.0) {
        return front;
    }
    match list.iter().find(|w| w.1 == 0 && w.2 >= 200.0 && w.3 >= 120.0) {
        Some(w) if part_of(w.0) => w.0,
        _ => front,
    }
}

/// The program file of a process.
pub(super) fn program(pid: i32) -> Option<PathBuf> {
    unsafe extern "C" {
        fn proc_pidpath(pid: i32, buffer: *mut u8, size: u32) -> i32;
    }
    let mut b = [0u8; 4096];
    let n = unsafe { proc_pidpath(pid, b.as_mut_ptr(), b.len() as u32) };
    (n > 0).then(|| PathBuf::from(String::from_utf8_lossy(&b[..n as usize]).into_owned()))
}

/// The identifier of an app bundle.
pub(super) fn identifier(app: &Path) -> Option<String> {
    use core_foundation::{base::TCFType, bundle::CFBundle, string::CFString, url::CFURL};
    let info = CFBundle::new(CFURL::from_path(app, true)?)?.info_dictionary();
    let v = info.find(CFString::from_static_string("CFBundleIdentifier"))?.clone();
    Some(unsafe { core_foundation::base::CFType::wrap_under_get_rule(v.as_CFTypeRef()) }.downcast::<CFString>()?.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELPER: &str = "/Applications/Cutter.app/Contents/Frameworks/Cutter.app/Contents/MacOS/Cutter";
    const MAIN: &str = "/Applications/Cutter.app/Contents/MacOS/Cutter";

    #[test]
    fn a_front_helper_without_a_window_gives_way_to_its_own_app_only() {
        let part = |p: i32| p == 1;
        let (main, sheet, other) = ((1, 0, 1512.0, 820.0), (1, 0, 720.0, 662.0), (7, 0, 900.0, 600.0));
        // The app's dialog and window lie on top; its helper (2) is in front.
        assert_eq!(works_in(2, &[sheet, main], part), 1);
        // A tooltip, a status item or a whole-screen dimmer above changes nothing.
        assert_eq!(works_in(2, &[(9, 25, 300.0, 300.0), (9, 101, 1512.0, 982.0), sheet, main], part), 1);
        // Another app's window on top: nothing stands in, the click is refused as before.
        assert_eq!(works_in(2, &[other, sheet, main], part), 2);
        // A helper with a window of its own is the one worked in.
        assert_eq!(works_in(2, &[(2, 0, 400.0, 300.0), main], part), 2);
        assert_eq!(works_in(2, &[sheet, (2, 3, 400.0, 300.0), main], part), 2);
        // An ordinary front app stays, with and without windows.
        assert_eq!(works_in(1, &[sheet, main], |_| false), 1);
        assert_eq!(works_in(3, &[main], |_| false), 3);
        assert_eq!(works_in(3, &[], part), 3);
    }

    #[test]
    fn a_helper_is_a_part_of_the_app_around_it_with_the_same_identifier() {
        let same = |_: &Path| Some("com.example.cutter".to_string());
        assert!(part_of(Path::new(HELPER), Path::new(MAIN), same));
        // The app itself, another app, and one that lies beside it.
        assert!(!part_of(Path::new(MAIN), Path::new(MAIN), same));
        assert!(!part_of(Path::new(HELPER), Path::new("/Applications/Other.app/Contents/MacOS/Other"), same));
        assert!(!part_of(Path::new(HELPER), Path::new("/usr/bin/true"), same));
        // Two helpers of one app: neither is the app.
        assert!(!part_of(Path::new(HELPER), Path::new(HELPER), same));
        // An app of its own that is only shipped inside another, and one that says nothing.
        let own = |p: &Path| Some(p.to_string_lossy().into_owned());
        assert!(!part_of(Path::new("/Applications/Tools.app/Contents/Applications/Phone.app/Contents/MacOS/Phone"), Path::new("/Applications/Tools.app/Contents/MacOS/Tools"), own));
        assert!(!part_of(Path::new(HELPER), Path::new(MAIN), |_| None));
    }

    #[test]
    fn a_program_and_an_identifier_are_read() {
        assert_eq!(program(std::process::id() as i32), std::env::current_exe().ok().and_then(|p| p.canonicalize().ok()));
        assert_eq!(program(-5), None);
        assert_eq!(identifier(Path::new("/System/Library/CoreServices/Finder.app")).as_deref(), Some("com.apple.finder"));
        assert_eq!(identifier(Path::new("/nowhere/None.app")), None);
    }
}
