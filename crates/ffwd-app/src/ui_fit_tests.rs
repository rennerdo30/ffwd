//! Every screen fits the window, down to the smallest one: no control is
//! outside it, where only a key could reach it (FF-83).

use super::repaint_tests::demo_ui;
use super::*;
use crate::demo;

/// Window sizes and scales: the smallest that is allowed, a small one, a
/// common one, and that with the text enlarged.
const SIZES: [(usize, usize, f32); 4] = [(720, 420, 1.0), (900, 600, 1.0), (1280, 800, 1.0), (1280, 800, 1.4)];

#[test]
fn every_control_is_inside_the_window() {
    let Some(mut ui) = demo_ui("list") else { return };
    let mut bad = Vec::new();
    for (w, h, scale) in SIZES {
        ui.resize(w, h, scale);
        let mut px = vec![0u32; w * h];
        for screen in demo::SCREENS {
            if demo::apply_screen(&mut ui, screen) != Ok(false) {
                continue;
            }
            ui.paint(&mut Canvas::new(&mut px, w, h), true);
            for (what, r) in crate::audit::outside(&ui) {
                bad.push(format!("{w}x{h} at {scale}, {screen}: {what} {r:?}"));
            }
            for (a, b, area) in crate::audit::overlaps(&ui) {
                bad.push(format!("{w}x{h} at {scale}, {screen}: {a} and {b} overlap by {area} px"));
            }
        }
    }
    assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
}

/// The toolbar with the longest that it can say: a branch name without end,
/// commits both ways, and an operation that runs.
#[test]
fn the_toolbar_fits_whatever_it_says() {
    let Some(mut ui) = demo_ui("list") else { return };
    let long: String = "feature/a-name-that-does-not-end-".repeat(5);
    let sizes = SIZES.into_iter().chain([(1040, 700, 1.0), (1920, 1200, 1.25)]);
    for (w, h, scale) in sizes {
        ui.resize(w, h, scale);
        for name in ["main", &long] {
            for op in [None, Some(Op::Fetch), Some(Op::PullRebase)] {
                ui.r.refs.head_branch = Some(name.into());
                if let Some(r) = ui.r.refs.refs.iter_mut().find(|r| r.is_head) {
                    (r.ahead, r.behind) = (128, 1024);
                }
                ui.r.op = op;
                let mut px = vec![0u32; w * h];
                ui.paint(&mut Canvas::new(&mut px, w, h), true);
                let what = format!("{w}x{h} at {scale}, {} letters, {op:?}", name.len());
                assert!(crate::audit::outside(&ui).is_empty(), "{what}: {:?}", crate::audit::outside(&ui));
                assert!(crate::audit::overlaps(&ui).is_empty(), "{what}: {:?}", crate::audit::overlaps(&ui));
                assert!(ui.search_rect.w >= ui.px(SEARCH_ICON), "{what}: {:?}", ui.search_rect);
            }
        }
    }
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
    press(&mut ui, RHit::Action(3));
    let (_, after) = plan(&ui);
    assert_ne!(after[3].0, "pick", "a click on the action changes it");
    press(&mut ui, RHit::Up(3));
    let (sel, moved) = plan(&ui);
    assert_eq!((sel, &moved[2].1), (2, &before[3].1), "the arrow moves the commit up");
}
