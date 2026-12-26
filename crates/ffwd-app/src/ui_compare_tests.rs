//! Comparisons in the history (FF-33), in real repositories.

use super::menu::{MenuAct, MenuItem};
use super::rewrite_tests::{Live, configure, git, scratch};
use super::*;
use ffwd_core::Git;

fn save(g: &Git, file: &str, text: &str, subject: &str) {
    std::fs::write(g.root.join(file), text).unwrap();
    g.output(&["add", "."]).unwrap();
    g.output(&["commit", "-q", "-m", subject]).unwrap();
}

fn act(items: &[MenuItem], prefix: &str) -> MenuAct {
    let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    let i = items.iter().find(|i| i.label.starts_with(prefix));
    i.and_then(|i| i.act.clone()).unwrap_or_else(|| panic!("no {prefix} in {labels:?}"))
}

fn paint(l: &mut Live) {
    let mut px = vec![0u32; 1280 * 800];
    l.ui.paint(&mut Canvas::new(&mut px, 1280, 800), true);
}

/// The menu of file `k` in the details pane.
fn file_menu(l: &mut Live, k: usize) -> Vec<MenuItem> {
    let r = l.ui.files_rect();
    let (x, y) = (r.x + 60, r.y + k as i32 * 26 + 13);
    l.ui.pointer(x, y);
    l.ui.right_click(x, y);
    let m = l.ui.menu.as_ref().expect("a menu").items.clone();
    l.ui.close_menu();
    m
}

/// What a comparison's file menu does is about the comparison, not about
/// the commit that happens to be selected.
#[test]
fn a_files_menu_in_a_comparison() {
    let base = scratch("compare-menu");
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    save(&g, "a.txt", "one\n", "first");
    save(&g, "a.txt", "two\n", "second");
    save(&g, "a.txt", "three\n", "third");
    let Some(mut l) = Live::open(&base) else { return };
    let (first, third) = (l.ui.r.commits[2].id, l.ui.r.commits[0].id);
    l.ui.start_compare(first, Some(third));
    l.wait("the comparison", |u| u.r.details.as_ref().is_some_and(|d| d.parents == [first]) && u.r.diff.is_some());
    paint(&mut l);
    let m = file_menu(&mut l, 0);
    let MenuAct::CopyPatch(src) = act(&m, "Copy as patch") else { panic!() };
    let to = base.join("out.patch");
    l.ui.make_patch(src, Some(to.clone()));
    l.wait("the patch", |u| u.notice.as_deref().is_some_and(|n| n.contains("patch")));
    let patch = std::fs::read_to_string(&to).unwrap_or_default();
    assert!(patch.contains("-one") && patch.contains("+three"), "{:?} / {patch}", l.ui.notice);
    let _ = std::fs::remove_dir_all(&base);
}

fn names(u: &Ui) -> Vec<(char, String)> {
    let files = u.r.details.as_ref().map(|d| d.files.clone()).unwrap_or_default();
    files.iter().map(|f| (f.status as char, f.path.to_string())).collect()
}

fn diff_text(u: &Ui) -> String {
    let lines = u.r.diff.as_ref().map(|d| d.lines.clone()).unwrap_or_default();
    lines.iter().map(|l| l.text.to_string()).collect::<Vec<_>>().join("\n")
}

/// A commit against the files on disk: committed, staged, unstaged and new
/// ones, and it follows them when they change.
#[test]
fn a_commit_against_the_working_tree() {
    let base = scratch("compare-disk");
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    save(&g, "a.txt", "one\n", "first");
    save(&g, "b.txt", "b\n", "second");
    std::fs::write(base.join("a.txt"), "two\n").unwrap();
    std::fs::write(base.join("new file.txt"), "x\ny").unwrap();
    std::fs::write(base.join("staged.txt"), "s\n").unwrap();
    g.output(&["add", "staged.txt"]).unwrap();
    let Some(mut l) = Live::open(&base) else { return };
    let first = l.ui.r.commits[1].id;
    // From the commit's menu, while another commit is selected.
    let MenuAct::Compare(a, b) = act(&l.ui.commit_menu(1), "Compare with the working tree") else { panic!() };
    assert_eq!((a, b), (first, None));
    l.ui.start_compare(a, b);
    l.wait("the comparison", |u| u.r.details.is_some() && u.r.diff.is_some());
    let want = [('M', "a.txt"), ('A', "b.txt"), ('?', "new file.txt"), ('A', "staged.txt")];
    assert_eq!(names(&l.ui), want.map(|(c, n)| (c, n.to_string())));
    let d = l.ui.r.details.clone().unwrap();
    assert_eq!((d.files[2].added, d.files[2].removed), (Some(2), Some(0)));
    assert_eq!(l.ui.compare_title((a, b)), format!("Changes from {} to the working tree", first.short(8)));
    // Each file's diff, also of the one Git does not know.
    for (i, text) in [(0, "one\ntwo"), (2, "x\ny"), (3, "s")] {
        l.ui.select_file(i);
        l.wait("the diff", |u| u.r.diff.as_ref().is_some_and(|x| x.path == d.files[i].path));
        let t = diff_text(&l.ui);
        assert!(text.split('\n').all(|w| t.contains(w)), "{}: {t}", d.files[i].path);
    }
    // The new file's menu gives a patch, too.
    paint(&mut l);
    let m = file_menu(&mut l, 2);
    assert!(!m.iter().any(|i| i.label.starts_with("Open in the diff tool") || i.label.starts_with("Blame")));
    let MenuAct::CopyPatch(src) = act(&m, "Copy as patch") else { panic!() };
    let to = base.with_extension("patch");
    l.ui.make_patch(src, Some(to.clone()));
    l.wait("the patch", |u| u.notice.as_deref().is_some_and(|n| n.contains("patch")));
    assert!(std::fs::read_to_string(&to).unwrap().contains("+x"));
    let _ = std::fs::remove_file(&to);
    // An edit in another program shows when the window looks again; the
    // file that is shown stays, and its diff stays until the new one comes.
    l.ui.select_file(0);
    l.wait("a.txt", |u| u.r.diff.as_ref().is_some_and(|x| &*x.path == "a.txt"));
    std::fs::write(base.join("a.txt"), "three\n").unwrap();
    std::fs::write(base.join("0.txt"), "0\n").unwrap();
    l.ui.on_tab_msg(1, Msg::Status(Default::default()));
    assert!(l.ui.r.diff.is_some());
    l.wait("the edit", |u| diff_text(u).contains("three"));
    assert_eq!((names(&l.ui)[0].1.as_str(), l.ui.r.sel_file), ("0.txt", 1));
    // Only Close: the files on disk are always the newer side.
    paint(&mut l);
    assert!(l.ui.compare_btns[0].is_empty() && !l.ui.compare_btns[1].is_empty());
    l.ui.key(Key::Esc);
    assert!(l.ui.r.compare.is_none());
    let sel = l.ui.r.commits[l.ui.r.sel].id;
    l.wait("the commit", |u| u.r.details.as_ref().is_some_and(|d| d.id == sel));
    let _ = std::fs::remove_dir_all(&base);
}

/// A branch from the sidebar, while Local Changes is open.
#[test]
fn a_branch_against_the_working_tree_from_another_view() {
    let base = scratch("compare-branch");
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    save(&g, "a.txt", "one\n", "first");
    g.output(&["branch", "old"]).unwrap();
    save(&g, "a.txt", "two\n", "second");
    let Some(mut l) = Live::open(&base) else { return };
    l.wait("the refs", |u| u.r.refs.key.is_some());
    l.ui.enter_changes();
    let MenuAct::Compare(a, b) = act(&l.ui.ref_menu("b:old"), "Compare old with the working tree") else { panic!() };
    l.ui.start_compare(a, b);
    assert!(l.ui.history_shown());
    assert_eq!(l.ui.compare_title((a, b)), "Changes from old to the working tree");
    l.wait("the comparison", |u| u.r.diff.is_some() && u.r.details.is_some());
    assert_eq!(names(&l.ui), [('M', "a.txt".to_string())]);
    let _ = std::fs::remove_dir_all(&base);
}

fn png(rgb: [u8; 3]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, 1, 1);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&rgb).unwrap();
    out
}

/// Images show the two ends, not the selected commit and its parent.
#[test]
fn images_in_a_comparison() {
    let base = scratch("compare-image");
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    let write = |level: u8| std::fs::write(base.join("p.png"), png([level, 0, 0])).unwrap();
    for level in [10, 20, 30] {
        write(level);
        g.output(&["add", "."]).unwrap();
        g.output(&["commit", "-q", "-m", &format!("red {level}")]).unwrap();
    }
    write(40);
    let Some(mut l) = Live::open(&base) else { return };
    let ids: Vec<Oid> = l.ui.r.commits.iter().map(|c| c.id).collect();
    for (to, new) in [(Some(ids[0]), 30), (None, 40)] {
        l.ui.r.diff_images = None;
        l.ui.start_compare(ids[2], to);
        l.wait("the images", |u| u.r.diff_images.as_ref().is_some_and(|x| x.0 == u.r.seq));
        let (_, old, now) = l.ui.r.diff_images.clone().unwrap();
        let red = |i: Option<Result<crate::image::Img, String>>| i.unwrap().unwrap().rgba[0];
        assert_eq!((red(old), red(now)), (10, new));
    }
    let _ = std::fs::remove_dir_all(&base);
}
