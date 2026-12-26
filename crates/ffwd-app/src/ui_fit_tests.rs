//! Every screen fits the window, down to the smallest one: no control is
//! outside it, where only a key could reach it (FF-83).

use super::repaint_tests::demo_ui;
use super::*;
use crate::demo;

/// Window sizes and scales: the smallest that is allowed, a small one, a
/// common one, and that with the text enlarged.
const SIZES: [(usize, usize, f32); 4] = [(720, 420, 1.0), (900, 600, 1.0), (1280, 800, 1.0), (1280, 800, 1.4)];

/// The demo window, once with this system's fonts and once with wide ones:
/// those of other systems are up to 17 % wider. (Verdana is, and every
/// Windows has it; elsewhere the system's own have to do.)
fn windows() -> Vec<(&'static str, Ui)> {
    let own = demo_ui("list").map(|ui| ("own fonts", ui));
    let wide = demo_ui("list").and_then(|mut ui| {
        let read = |p: &str| std::fs::read(p).ok().and_then(TextEngine::parse);
        let (plain, bold) = (read(r"C:\Windows\Fonts\verdana.ttf")?, read(r"C:\Windows\Fonts\verdanab.ttf")?);
        (ui.f.ui, ui.f.semi) = (ui.te.add(plain), ui.te.add(bold));
        Some(("wide fonts", ui))
    });
    own.into_iter().chain(wide).collect()
}

#[test]
fn every_control_is_inside_the_window() {
    let mut bad = Vec::new();
    for (fonts, mut ui) in windows() {
        // The last one with its left columns dragged as narrow as they go.
        let narrow = (1280, 800, 1.0);
        for (i, (w, h, scale)) in SIZES.into_iter().chain([narrow]).enumerate() {
            if i == SIZES.len() {
                for s in [Split::ChangesLeft, Split::FilesTree] {
                    ui.split_set(s, Some(1.0));
                }
            }
            ui.resize(w, h, scale);
            let mut px = vec![0u32; w * h];
            for screen in demo::SCREENS {
                if demo::apply_screen(&mut ui, screen) != Ok(false) {
                    continue;
                }
                ui.paint(&mut Canvas::new(&mut px, w, h), true);
                let what = format!("{w}x{h} at {scale}, {fonts}, {screen}");
                bad.extend(crate::audit::outside(&ui).iter().map(|(t, r)| format!("{what}: {t} {r:?}")));
                let over = crate::audit::overlaps(&ui);
                bad.extend(over.iter().map(|(a, b, n)| format!("{what}: {a:?} and {b:?} overlap by {n} px")));
            }
        }
    }
    assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
}

/// The toolbar with the longest that it can say: a branch name without end,
/// commits both ways, and an operation that runs.
#[test]
fn the_toolbar_fits_whatever_it_says() {
    let long: String = "feature/a-name-that-does-not-end-".repeat(5);
    for (fonts, mut ui) in windows() {
        for (w, h, scale) in SIZES.into_iter().chain([(1040, 700, 1.0), (1920, 1200, 1.25)]) {
            ui.resize(w, h, scale);
            let mut px = vec![0u32; w * h];
            for name in ["main", &long] {
                for op in [None, Some(Op::Fetch), Some(Op::PullRebase)] {
                    ui.r.refs.head_branch = Some(name.into());
                    if let Some(r) = ui.r.refs.refs.iter_mut().find(|r| r.is_head) {
                        (r.ahead, r.behind) = (128, 1024);
                    }
                    ui.r.op = op;
                    ui.paint(&mut Canvas::new(&mut px, w, h), true);
                    let what = format!("{w}x{h} at {scale}, {fonts}, {} letters, {op:?}", name.len());
                    assert!(crate::audit::outside(&ui).is_empty(), "{what}: {:?}", crate::audit::outside(&ui));
                    assert!(crate::audit::overlaps(&ui).is_empty(), "{what}: {:?}", crate::audit::overlaps(&ui));
                    assert!(ui.search_rect.w >= ui.px(SEARCH_ICON), "{what}: {:?}", ui.search_rect);
                }
            }
        }
    }
}

/// The banner of a stopped operation in every width of its pane, with one
/// conflict, several, and while a commit is being edited: all its buttons
/// are there, and it says what is going on.
#[test]
fn the_banner_fits_in_every_width() {
    use super::conflict_view::KHit;
    let all = [KHit::Abort, KHit::AllTheirs, KHit::AllOurs, KHit::Continue];
    let mut bad = Vec::new();
    for (fonts, mut ui) in windows() {
        for screen in ["conflict", "changes-editing"] {
            for (scale, width) in [(1.0, 1.0), (1.0, 300.0), (1.0, 420.0), (1.0, 500.0), (1.0, 620.0), (1.4, 1.0)] {
                ui.resize(1280, 800, scale);
                ui.split_set(Split::ChangesLeft, Some(width));
                assert_eq!(demo::apply_screen(&mut ui, screen), Ok(false));
                for conflicts in if screen == "conflict" { vec![1, 2, 12] } else { vec![0] } {
                    ui.r.changes.conflicts = conflicts;
                    let mut px = vec![0u32; 1280 * 800];
                    ui.paint(&mut Canvas::new(&mut px, 1280, 800), true);
                    let what = format!("{screen}, {width} wide at {scale}, {fonts}, {conflicts} conflicts");
                    bad.extend(crate::audit::outside(&ui).iter().map(|(t, r)| format!("{what}: {t} {r:?} is outside")));
                    let over = crate::audit::overlaps(&ui);
                    bad.extend(over.iter().map(|(a, b, n)| format!("{what}: {a:?} and {b:?} overlap by {n} px")));
                    let has = |k: KHit| ui.r.changes.hits.iter().any(|h| h.1 == changes_view::CHit::Conflict(k));
                    let wanted = match conflicts {
                        0 => vec![KHit::Abort, KHit::Split, KHit::Continue],
                        1 => vec![KHit::Abort],
                        _ => all[..3].to_vec(),
                    };
                    bad.extend(wanted.into_iter().filter(|k| !has(*k)).map(|k| format!("{what}: no {k:?}")));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
}

/// Pointing at the button of a running operation offers to cancel it, and
/// nothing moves under the pointer.
#[test]
fn the_toolbar_stays_put_under_the_pointer() {
    let Some(mut ui) = demo_ui("list") else { return };
    for (w, h, scale) in SIZES {
        ui.resize(w, h, scale);
        ui.r.op = Some(Op::PullRebase);
        let mut px = vec![0u32; w * h];
        let mut places = |ui: &mut Ui| {
            ui.paint(&mut Canvas::new(&mut px, w, h), true);
            ui.top_buttons.iter().map(|b| b.0).collect::<Vec<_>>()
        };
        ui.pointer(1, h as i32 - 1);
        let rest = places(&mut ui);
        let pull = ui.top_buttons.iter().find(|b| b.1 == TopAction::Pull).unwrap().0;
        for x in [pull.x + 2, pull.right() - 2] {
            ui.pointer(x, pull.y + pull.h / 2);
            assert_eq!(places(&mut ui), rest, "{w}x{h} at {scale}");
        }
    }
}

/// The buttons in a row of the rebase plan work by mouse, and the row itself
/// still selects.
#[test]
fn the_rebase_plan_by_mouse() {
    use super::rebase_view::{RHit, RebaseState};
    let Some(mut ui) = demo_ui("list") else { return };
    assert_eq!(demo::apply_screen(&mut ui, "rebase"), Ok(false));
    let plan = |ui: &Ui| match &ui.r.rebase {
        Some(RebaseState::Ready(p)) => {
            let steps: Vec<(String, String)> =
                p.steps.iter().rev().map(|s| (s.action.name().to_string(), s.subject.clone())).collect();
            (p.sel, steps)
        }
        _ => panic!("no plan"),
    };
    let press = |ui: &mut Ui, hit: RHit| {
        let mut px = vec![0u32; ui.w * ui.h];
        ui.paint(&mut Canvas::new(&mut px, ui.w, ui.h), true);
        let Some(RebaseState::Ready(p)) = &ui.r.rebase else { panic!() };
        let r = p.hits.iter().find(|h| h.1 == hit).unwrap_or_else(|| panic!("no {hit:?}")).0;
        // The middle: of a row, that is its subject.
        let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
        ui.pointer(x, y);
        ui.click(x, y);
    };
    press(&mut ui, RHit::Row(3));
    let (sel, before) = plan(&ui);
    assert_eq!((sel, before[3].0.as_str()), (3, "pick"));
    // A click on the action offers what else can happen to it.
    press(&mut ui, RHit::Action(3));
    let labels: Vec<String> = ui.menu.as_ref().unwrap().items.iter().map(|i| i.label.clone()).collect();
    let k = labels.iter().position(|l| l.starts_with("Stop there to change it")).unwrap();
    ui.menu_activate(k);
    let (_, after) = plan(&ui);
    assert_eq!(after[3].0, "edit");
    press(&mut ui, RHit::Up(3));
    let (sel, moved) = plan(&ui);
    assert_eq!((sel, &moved[2].1), (2, &before[3].1), "the arrow moves the commit up");
}

/// In a narrow column one of the commit's two switches is only in the menu
/// of the message's options, and works from there.
#[test]
fn every_commit_option_in_a_narrow_column() {
    use super::changes_view::CHit;
    let Some(mut ui) = demo_ui("list") else { return };
    ui.split_set(Split::ChangesLeft, Some(1.0));
    ui.resize(1280, 800, 1.0);
    assert_eq!(demo::apply_screen(&mut ui, "changes"), Ok(false));
    let boxes = |ui: &mut Ui| {
        let mut px = vec![0u32; 1280 * 800];
        ui.paint(&mut Canvas::new(&mut px, 1280, 800), true);
        let has = |h: CHit| ui.r.changes.hits.iter().any(|x| x.1 == h);
        (has(CHit::Amend), has(CHit::SkipHooks), has(CHit::PushAfter), has(CHit::MessageOptions))
    };
    let choose = |ui: &mut Ui, label: &str| {
        let items = ui.message_menu();
        let k = items.iter().position(|i| i.label == label);
        let k = k.unwrap_or_else(|| panic!("no {label} in {:?}", items.iter().map(|i| &i.label).collect::<Vec<_>>()));
        ui.open_menu(20, 20, items);
        ui.menu_activate(k);
    };
    ui.r.changes.skip_hooks = false;
    ui.set_push_after(false);
    assert_eq!(boxes(&mut ui), (true, false, true, true));
    choose(&mut ui, "Skip the hooks");
    assert!(ui.r.changes.skip_hooks);
    // What is switched on shows.
    assert_eq!(boxes(&mut ui), (true, true, false, true));
    choose(&mut ui, "Push after the commit");
    assert!(ui.push_after_commit());
    choose(&mut ui, "✓ Skip the hooks");
    assert!(!ui.r.changes.skip_hooks);
    // Room for all of them: nothing is left out.
    ui.split_set(Split::ChangesLeft, None);
    ui.resize(1920, 800, 1.0);
    let mut px = vec![0u32; 1920 * 800];
    ui.paint(&mut Canvas::new(&mut px, 1920, 800), true);
    let shown = |h: CHit| ui.r.changes.hits.iter().any(|x| x.1 == h);
    assert!(shown(CHit::SkipHooks) && shown(CHit::PushAfter) && shown(CHit::MessageOptions));
}
