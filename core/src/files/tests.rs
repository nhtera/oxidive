use super::*;

/// A pretend home folder of its own, never the user's.
struct Home(PathBuf);
impl Home {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("oxidive-files-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        for d in ["Desktop", "Downloads", "Documents", ".Trash", ".ssh", "Library/Preferences"] {
            std::fs::create_dir_all(p.join(d)).unwrap();
        }
        test_root(&p).unwrap();
        Self(p.canonicalize().unwrap())
    }
    fn put(&self, p: &str, t: &str) {
        std::fs::create_dir_all(self.0.join(p).parent().unwrap()).unwrap();
        std::fs::write(self.0.join(p), t).unwrap();
    }
    fn read(&self, p: &str) -> Option<String> {
        std::fs::read_to_string(self.0.join(p)).ok()
    }
    /// Every file and folder with its content.
    fn all(&self) -> Vec<String> {
        fn walk(p: &Path, root: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(p).unwrap().flatten() {
                let q = e.path();
                let name = q.strip_prefix(root).unwrap().display().to_string();
                if e.metadata().unwrap().is_dir() {
                    out.push(format!("{name}/"));
                    walk(&q, root, out);
                } else {
                    out.push(format!("{name}={}", std::fs::read_to_string(&q).unwrap_or_default()));
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.0, &self.0, &mut out);
        out.sort();
        out
    }
    fn run(&self, a: Value) -> (Result<Value>, Vec<UndoStep>) {
        let mut undo = Vec::new();
        let r = run(&a, &self.0, &|| false, &mut |_| Some(true), &mut undo).map(|(v, _)| v);
        (r, undo)
    }
    fn ok(&self, a: Value) -> (Value, Vec<UndoStep>) {
        let (r, u) = self.run(a);
        (r.unwrap(), u)
    }
    fn no(&self, a: Value) -> String {
        let before = self.all();
        let (r, u) = self.run(a.clone());
        let e = match r {
            Ok(v) => panic!("{a} went through: {v}"),
            Err(e) => e.to_string(),
        };
        assert!(u.is_empty(), "{a}");
        assert_eq!(before, self.all(), "a refused call changed something: {a}");
        e
    }
    fn back(&self, steps: &[UndoStep]) -> usize {
        steps.iter().rev().filter(|s| undo(s, &self.0)).count()
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_new_folder_by_its_name_and_the_folder_it_goes_in() {
    let h = Home::new("named");
    for args in [json!({"op": "new_folder", "paths": ["~/Desktop"], "name": "Invoices"}), json!({"op": "new_folder", "paths": ["~/Desktop/Bills"], "name": "Bills"})] {
        let (r, _) = h.ok(args.clone());
        let name = args["name"].as_str().unwrap();
        assert_eq!(r["made"], json!([format!("~/Desktop/{name}")]), "{r}");
        assert!(h.0.join(format!("Desktop/{name}")).is_dir());
    }
    assert!(!h.0.join("Desktop/Bills/Bills").exists());
    h.no(json!({"op": "new_folder", "paths": ["~/Desktop"], "name": "a/b"}));
}

#[test]
fn sorting_a_folder_and_undoing_it_leaves_everything_as_it_was() {
    let h = Home::new("sort");
    for (f, t) in [("a.pdf", "1"), ("B.PDF", "2"), ("ảnh.png", "3"), ("c.png", "4"), ("notes.txt", "5")] {
        h.put(&format!("Downloads/{f}"), t);
    }
    let before = h.all();
    let mut steps = Vec::new();
    for a in [
        json!({"op": "new_folder", "paths": ["~/Downloads/PDF/2026", "~/Downloads/Ảnh"]}),
        json!({"op": "move", "paths": ["~/Downloads/*.pdf"], "to": "~/Downloads/PDF/2026"}),
        json!({"op": "move", "paths": ["~/Downloads/*.png"], "to": "~/Downloads/Ảnh"}),
        json!({"op": "rename", "paths": ["~/Downloads/notes.txt"], "name": "Ghi chú"}),
        json!({"op": "copy", "paths": ["~/Downloads/Ghi chú.txt"], "to": "~/Documents"}),
    ] {
        steps.extend(h.ok(a).1);
    }
    assert_eq!(h.read("Downloads/PDF/2026/B.PDF").as_deref(), Some("2"));
    assert_eq!(h.read("Downloads/Ảnh/ảnh.png").as_deref(), Some("3"));
    assert_eq!(h.read("Downloads/Ghi chú.txt").as_deref(), Some("5"));
    assert_eq!(h.read("Documents/Ghi chú.txt").as_deref(), Some("5"));
    assert_eq!(h.back(&steps), steps.len());
    // Only the copy is somewhere new: in the Trash.
    let mut after = h.all();
    after.retain(|l| l != ".Trash/Ghi chú.txt=5");
    assert_eq!(before, after);
}

#[test]
fn nothing_is_ever_overwritten_and_a_refused_list_moves_nothing() {
    let h = Home::new("over");
    h.put("Downloads/a.txt", "new");
    h.put("Downloads/z.txt", "z");
    h.put("Documents/Z.txt", "old");
    let e = h.no(json!({"op": "move", "paths": ["~/Downloads/a.txt", "~/Downloads/z.txt"], "to": "~/Documents"}));
    assert!(e.contains("nothing is ever overwritten"), "{e}");
    h.no(json!({"op": "copy", "paths": ["~/Downloads/z.txt"], "to": "~/Documents"}));
    h.no(json!({"op": "rename", "paths": ["~/Downloads/a.txt"], "name": "z.txt"}));
    h.no(json!({"op": "new_folder", "paths": ["~/Downloads/a.txt"]}));
    h.put("Desktop/a.txt", "other");
    h.no(json!({"op": "move", "paths": ["~/Downloads/a.txt", "~/Desktop/a.txt"], "to": "~/Documents"}));
    // The disk's own check, past every check above.
    assert!(shift(&h.0.join("Downloads/z.txt"), &h.0.join("Documents/Z.txt")).is_err());
    assert!(copy(&h.0.join("Downloads/z.txt"), &h.0.join("Documents/Z.txt"), &|| false).is_err());
    assert_eq!(h.read("Documents/Z.txt").as_deref(), Some("old"));
}

#[test]
fn places_that_are_not_the_users_files_are_refused() {
    let h = Home::new("bounds");
    h.put("Downloads/a.txt", "a");
    h.put(".ssh/id", "key");
    h.put("Library/Preferences/x.plist", "p");
    h.put("Desktop/Tool.app/Contents/x", "x");
    std::os::unix::fs::symlink(h.0.join(".ssh"), h.0.join("Desktop/link")).unwrap();
    std::os::unix::fs::symlink("/etc", h.0.join("Desktop/etc")).unwrap();
    for to in ["/tmp", "/etc", "/", "/Volumes", "~/.ssh", "~/Library/Preferences", "~/Desktop/link", "~/Desktop/etc", "~/Desktop/../.ssh", "Documents", "~/Desktop/Tool.app/Contents", "~/.Trash", "~/nowhere", "~root/x"] {
        h.no(json!({"op": "copy", "paths": ["~/Downloads/a.txt"], "to": to}));
        h.no(json!({"op": "move", "paths": ["~/Downloads/a.txt"], "to": to}));
    }
    for from in ["~/.ssh/id", "~/Desktop/link/id", "/etc/hosts", "~/Desktop/etc/hosts", "~/Library/Preferences/x.plist", "~/Desktop", "~", "~/Library", "~/Desktop/Tool.app", "~/Downloads/none.txt", "~/Downloads/*.zip"] {
        h.no(json!({"op": "copy", "paths": [from], "to": "~/Documents"}));
        h.no(json!({"op": "move", "paths": [from], "to": "~/Documents"}));
    }
    for from in ["~/.ssh", "~/Desktop/link", "/etc", "~/Library/Preferences"] {
        h.no(json!({"op": "list", "paths": [from]}));
    }
    for p in ["~/.hidden", "~/Library/New", "/tmp/oxidive-x", "~/Downloads/a/../b", "~/Desktop/link/x", "~/Desktop/a:b"] {
        h.no(json!({"op": "new_folder", "paths": [p]}));
    }
    for n in ["../b.txt", "x/y.txt", ".hidden", ""] {
        h.no(json!({"op": "rename", "paths": ["~/Downloads/a.txt"], "name": n}));
    }
    h.no(json!({"op": "delete", "paths": ["~/Downloads/a.txt"]}));
    h.no(json!({"op": "move", "paths": ["~/Downloads/a.txt"]}));
    h.no(json!({"op": "move", "paths": [], "to": "~/Documents"}));
}

#[test]
fn undo_leaves_alone_what_changed_since() {
    let h = Home::new("undo");
    h.put("Downloads/a.txt", "a");
    let (_, copied) = h.ok(json!({"op": "copy", "paths": ["~/Downloads/a.txt"], "to": "~/Documents"}));
    h.put("Documents/a.txt", "worked on");
    assert_eq!(h.back(&copied), 0);
    assert_eq!(h.read("Documents/a.txt").as_deref(), Some("worked on"));

    let (_, moved) = h.ok(json!({"op": "move", "paths": ["~/Downloads/a.txt"], "to": "~/Desktop"}));
    h.put("Downloads/a.txt", "another");
    assert_eq!(h.back(&moved), 0);
    assert_eq!((h.read("Downloads/a.txt").as_deref(), h.read("Desktop/a.txt").as_deref()), (Some("another"), Some("a")));

    let (_, made) = h.ok(json!({"op": "new_folder", "paths": ["~/Desktop/Trips"]}));
    h.put("Desktop/Trips/plan.txt", "p");
    assert_eq!(h.back(&made), 0);
    assert_eq!(h.read("Desktop/Trips/plan.txt").as_deref(), Some("p"));
}

#[test]
fn names_folders_and_links() {
    let h = Home::new("names");
    h.put("Documents/report.pdf", "r");
    h.put("Documents/Trip/one.txt", "1");
    assert_eq!(h.ok(json!({"op": "rename", "paths": ["~/Documents/report.pdf"], "name": "Q3 v1.2"})).0["now_at"][0], "~/Documents/Q3 v1.2.pdf");
    // Only the case of the letters.
    let (v, u) = h.ok(json!({"op": "rename", "paths": ["~/Documents/Trip"], "name": "TRIP"}));
    assert_eq!(v["now_at"][0], "~/Documents/TRIP");
    assert!(h.all().contains(&"Documents/TRIP/".to_string()));
    assert_eq!(h.back(&u), 1);
    assert!(h.all().contains(&"Documents/Trip/".to_string()));
    // A copy beside the first, and a folder with what is in it.
    assert_eq!(h.ok(json!({"op": "copy", "paths": ["~/Documents/Trip"]})).0["now_at"][0], "~/Documents/Trip copy");
    assert_eq!(h.ok(json!({"op": "copy", "paths": "~/Documents/Trip/one.txt"})).0["now_at"][0], "~/Documents/Trip/one copy.txt");
    assert_eq!(h.read("Documents/Trip copy/one.txt").as_deref(), Some("1"));
    h.no(json!({"op": "move", "paths": ["~/Documents/Trip"], "to": "~/Documents/Trip"}));
    // A link is moved, not what it points to.
    std::os::unix::fs::symlink(h.0.join("Documents/Trip/one.txt"), h.0.join("Desktop/one")).unwrap();
    h.ok(json!({"op": "move", "paths": ["~/Desktop/one"], "to": "~/Downloads"}));
    assert!(h.0.join("Downloads/one").symlink_metadata().unwrap().is_symlink());
    assert_eq!(h.read("Documents/Trip/one.txt").as_deref(), Some("1"));
    // Already where it belongs.
    assert_eq!(h.ok(json!({"op": "move", "paths": ["~/Downloads/one"], "to": "~/Downloads"})).0["count"], 0);
}

#[test]
fn a_stop_halfway_can_still_be_undone() {
    let h = Home::new("stop");
    for i in 0..5 {
        h.put(&format!("Downloads/{i}.txt"), "x");
    }
    let before = h.all();
    let (n, mut undo) = (std::cell::Cell::new(0), Vec::new());
    let r = run(&json!({"op": "move", "paths": ["~/Downloads/*.txt"], "to": "~/Documents"}), &h.0, &|| n.replace(n.get() + 1) >= 3, &mut |_| Some(true), &mut undo);
    assert!(r.unwrap_err().to_string().contains("3 of 5"));
    assert_eq!(undo.len(), 3);
    assert_eq!(h.back(&undo), 3);
    assert_eq!(before, h.all());
}

#[test]
fn the_star() {
    for (p, n, want) in [("*.pdf", "a.pdf", true), ("*.pdf", "a.pdf.txt", false), ("a*b*c", "a-b-c", true), ("a*b*c", "acb", false), ("*", "x", true), ("ab*ba", "aba", false), ("a*", "a", true)] {
        assert_eq!(matches(p, n), want, "{p} {n}");
    }
}

/// The guard of these tests: no root outside the temporary folder, none that
/// links out of it, and the temporary folder itself is none either.
#[test]
fn a_test_works_in_a_temporary_folder_only() {
    let h = Home::new("root");
    assert!(test_root(&h.0).is_ok());
    let link = h.0.join("way-out");
    std::os::unix::fs::symlink("/usr", &link).unwrap();
    for bad in [Path::new("/usr"), Path::new("/"), &link, &std::env::temp_dir()] {
        assert!(test_root(bad).is_err(), "{}", bad.display());
        let mut undo = Vec::new();
        assert!(run(&json!({"op": "list", "paths": ["~/bin"]}), bad, &|| false, &mut |_| Some(true), &mut undo).is_err(), "{}", bad.display());
    }
}

/// The user sees the whole change before the first file moves, with the files
/// inside folders counted, and a no leaves everything as it was.
#[test]
fn a_change_is_put_to_the_user_first() {
    let h = Home::new("ask");
    for i in 0..30 {
        h.put(&format!("Downloads/Ảnh Huế/{i}.jpg"), "x");
    }
    h.put("Downloads/a.pdf", "a");
    let before = h.all();
    let ask = |a: Value, say: Option<bool>| {
        let (mut seen, mut undo) = (Vec::new(), Vec::new());
        let r = run(&a, &h.0, &|| false, &mut |b| { seen.push((b.op.clone(), b.files, b.from.clone(), b.to.clone(), b.some(false))); say }, &mut undo);
        (r, seen, undo)
    };
    let all = json!({"op": "move", "paths": ["~/Downloads/*"], "to": "~/Documents"});
    for say in [Some(false), None] {
        let (r, seen, undo) = ask(all.clone(), say);
        assert!(r.is_err() && undo.is_empty());
        assert_eq!(seen, vec![("move".into(), 31, "~/Downloads".into(), "~/Documents".into(), "a.pdf, Ảnh Huế".into())]);
        assert_eq!(before, h.all());
    }
    // Renaming a folder moves nothing in it.
    let (_, seen, undo) = ask(json!({"op": "rename", "paths": ["~/Downloads/Ảnh Huế"], "name": "Huế"}), Some(true));
    assert_eq!((seen[0].1, undo.len()), (1, 1));
    assert_eq!(h.back(&undo), 1);
    // Looking asks nothing, and a refused call is refused before the question.
    assert!(ask(json!({"op": "list", "paths": ["~/Downloads"]}), None).1.is_empty());
    assert!(ask(json!({"op": "move", "paths": ["~/Downloads/none"], "to": "~/Documents"}), None).1.is_empty());
}

/// What the user did while the card was up counts: nothing is changed then.
#[test]
fn files_that_changed_while_the_user_was_asked_stay() {
    let h = Home::new("meanwhile");
    h.put("Downloads/a.txt", "a");
    h.put("Downloads/b.txt", "b");
    for gone in [true, false] {
        let mut undo = Vec::new();
        let r = run(&json!({"op": "move", "paths": ["~/Downloads/*.txt"], "to": "~/Documents"}), &h.0, &|| false, &mut |_| {
            if gone { std::fs::remove_file(h.0.join("Downloads/b.txt")).unwrap() } else { h.put("Documents/b.txt", "the user's own") }
            Some(true)
        }, &mut undo);
        assert!(r.unwrap_err().to_string().contains("changed while the user was asked"));
        assert!(undo.is_empty() && h.read("Downloads/a.txt").is_some());
        h.put("Downloads/b.txt", "b");
    }
}

/// An undo puts back what it can and leaves the rest where it is.
#[test]
fn an_undo_goes_on_past_a_file_it_cannot_put_back() {
    let h = Home::new("some");
    for i in 0..5 {
        h.put(&format!("Downloads/{i}.txt"), &i.to_string());
    }
    let (_, undo) = h.ok(json!({"op": "move", "paths": ["~/Downloads/*.txt"], "to": "~/Documents"}));
    // One old place is taken, one file is gone.
    h.put("Downloads/1.txt", "new");
    std::fs::remove_file(h.0.join("Documents/3.txt")).unwrap();
    assert_eq!(h.back(&undo), 3);
    assert_eq!((h.read("Downloads/1.txt").as_deref(), h.read("Documents/1.txt").as_deref()), (Some("new"), Some("1")));
    assert_eq!(h.read("Downloads/4.txt").as_deref(), Some("4"));
}

/// Names as people write them, composed and decomposed.
#[test]
fn odd_vietnamese_folder_names_work() {
    let h = Home::new("viet");
    for (i, dir) in ["Hồ sơ – “Tết” (năm 2026) & đ.án", "A\u{309}nh cu\u{31b}\u{301}i", "  hai  dấu cách "].iter().enumerate() {
        h.put(&format!("Downloads/{i}.txt"), "x");
        std::fs::create_dir_all(h.0.join("Documents").join(dir)).unwrap();
        let before = h.all();
        let (_, undo) = h.ok(json!({"op": "move", "paths": [format!("~/Downloads/{i}.txt")], "to": format!("~/Documents/{dir}/")}));
        assert!(h.0.join("Documents").join(dir).join(format!("{i}.txt")).exists(), "{dir}");
        assert_eq!(h.back(&undo), 1);
        assert_eq!(before, h.all());
    }
}
