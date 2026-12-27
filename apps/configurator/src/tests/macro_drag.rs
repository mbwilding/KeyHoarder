use super::*;
use macros::Step::*;

fn editor(steps: macros::Macro) -> Runtime<State> {
    let mut rt = runtime(without_factory_actions());
    change(&mut rt, |s| {
        s.new_macro();
        s.add_steps(steps);
    });
    rt
}

fn stored(rt: &mut Runtime<State>) -> macros::Macro {
    macros::parse(&device_table(&mut rt.state, Table::Macros, 2048)).remove(0)
}

fn destination(rt: &Runtime<State>) -> Option<(usize, usize)> {
    let drag = rt.state.ui.macro_drag?;
    Some((drag.from, drag.to?))
}

#[test]
fn dragging_a_wide_step_opens_a_gap_and_only_writes_on_drop() {
    let original = vec![Tap(4), Delay(100), Tap(5), Up(225), Tap(6)];
    let mut rt = editor(original.clone());
    let [x, y, w, _] = rt.presented("step/3").unwrap().0;
    let (tx, ty) = rt.find("step/1").unwrap();
    let before = rt.presented("step/1").unwrap().0;
    assert!(w > before[2]);
    rt.pointer_down(x + 16., y + 15.);
    rt.pointer_move(tx, ty);
    rt.frame(1. / 60.);
    rt.frame(1. / 60.);
    let midway = rt.presented("step/1").unwrap().0[0];
    settle(&mut rt);
    assert_eq!(destination(&rt), Some((3, 1)));
    let [left, top, width, _] = rt.presented("drag-step").unwrap().0;
    assert!(width >= w && (left + width / 2. - tx).abs() < 1. && top < y);
    rt.pointer_move(tx + 8., ty);
    settle(&mut rt);
    let moved = rt.presented("drag-step").unwrap().0[0];
    assert!((moved - left - 8.).abs() < 1.);
    let gap = rt.presented("step-gap").unwrap().0;
    let after = rt.presented("step/1").unwrap().0;
    assert!(before[0] < midway && midway < after[0]);
    assert_eq!(gap, [before[0], y, w, before[3]]);
    assert_eq!(after[0], before[0] + w + 4.);
    assert_eq!(rt.state.ready().unwrap().macros[0], original);
    assert_eq!(stored(&mut rt), original);

    rt.pointer_up(tx + 8., ty);
    settle(&mut rt);
    assert!(rt.presented("step-gap").is_none());
    assert!(rt.presented("drag-step").is_none());
    assert_eq!(rt.state.ui.macro_step, Some(1));
    assert_eq!(rt.presented("step/1").unwrap().0, gap);
    assert_eq!(
        stored(&mut rt),
        [Tap(4), Up(225), Delay(100), Tap(5), Tap(6)]
    );
}

#[test]
fn dragging_back_over_the_origin_and_into_empty_space_moves_to_the_end() {
    let mut rt = editor(vec![Tap(4), Delay(35), Tap(4), Tap(5)]);
    let (x, y) = rt.find("step/1").unwrap();
    let (left, _) = rt.find("step/0").unwrap();
    let (last, _) = rt.find("step/3").unwrap();
    rt.pointer_down(x, y);
    for (at, to) in [(left, 0), (x, 1), (last, 3), (last + 150., 3)] {
        rt.pointer_move(at, y);
        settle(&mut rt);
        assert_eq!(destination(&rt), Some((1, to)));
    }
    rt.pointer_up(last + 150., y);
    settle(&mut rt);
    assert_eq!(rt.state.ui.macro_step, Some(3));
    assert_eq!(stored(&mut rt), [Tap(4), Tap(4), Tap(5), Delay(35)]);
}

#[test]
fn cancelling_a_drag_preserves_the_selection_and_the_macro() {
    let original = vec![Tap(4), Delay(35), Tap(5)];
    let mut rt = editor(original.clone());
    click(&mut rt, "step/1");
    let (x, y) = rt.find("step/0").unwrap();
    let (end, _) = rt.find("step/2").unwrap();
    for (escape, dx, dy) in [(true, end, y), (false, end, y - 80.), (false, x, y)] {
        rt.pointer_down(x, y);
        rt.pointer_move(end, y);
        settle(&mut rt);
        assert_eq!(destination(&rt), Some((0, 2)));
        if escape {
            press(&mut rt, rune::Key::Escape, Default::default());
        } else {
            rt.pointer_move(dx, dy);
        }
        rt.pointer_up(dx, dy);
        settle(&mut rt);
        assert!(rt.state.ui.macro_drag.is_none());
        assert_eq!(rt.state.ui.macro_step, Some(1));
        assert_eq!(stored(&mut rt), original);
    }
}

#[test]
fn sliding_steps_do_not_retarget_a_slow_drag() {
    let mut rt = editor(vec![Tap(4), Delay(100), Tap(6), Tap(7)]);
    let (x, y) = rt.find("step/0").unwrap();
    let (last, _) = rt.find("step/3").unwrap();
    let centres = [0, 1, 2].map(|i| rt.find(&format!("step/{i}")).unwrap().0);
    rt.pointer_down(x, y);
    rt.pointer_move(last, y);
    settle(&mut rt);
    for to in (0..3).rev() {
        let at = centres[to];
        rt.pointer_move(at, y);
        settle(&mut rt);
        assert_eq!(destination(&rt), Some((0, to)));
        rt.pointer_move(at + 1., y);
        settle(&mut rt);
        assert_eq!(destination(&rt), Some((0, to)));
    }
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.ui.macro_step, None);
}

#[test]
fn dragging_near_the_edge_scrolls_through_a_long_macro() {
    let mut rt = editor((4..22).map(Tap).collect());
    let (x, y) = rt.find("step/0").unwrap();
    let [left, _, width, _] = rt.presented("timeline").unwrap().0;
    let edge = left + width - 4.;
    rt.pointer_down(x, y);
    rt.pointer_move(edge, y);
    rt.frame(1. / 60.);
    let first_target = destination(&rt).unwrap().1;
    for _ in 0..90 {
        rt.frame(1. / 60.);
    }
    let last_target = destination(&rt).unwrap().1;
    assert!(first_target < last_target);
    rt.pointer_up(edge, y);
    settle(&mut rt);
    assert_eq!(stored(&mut rt)[last_target], Tap(4));
}

#[test]
fn small_movements_select_and_arrow_buttons_still_move_the_step() {
    let mut rt = editor(vec![Tap(4), Delay(50), Tap(6)]);
    let (x, y) = rt.find("step/1").unwrap();
    let near = x + rune::drag_out::DRAG_THRESHOLD + 1.;
    rt.pointer_down(x, y);
    rt.pointer_move(near, y);
    rt.pointer_up(near, y);
    settle(&mut rt);
    assert_eq!(rt.state.ui.macro_step, Some(1));
    click(&mut rt, "step-right");
    assert_eq!(stored(&mut rt), [Tap(4), Tap(6), Delay(50)]);
    click(&mut rt, "step-left");
    assert_eq!(stored(&mut rt), [Tap(4), Delay(50), Tap(6)]);
}

#[test]
fn a_drag_cannot_reorder_an_updated_or_recording_macro() {
    let mut rt = editor(vec![Tap(4), Tap(5), Tap(6)]);
    let (x, y) = rt.find("step/0").unwrap();
    let (end, _) = rt.find("step/2").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(end, y);
    settle(&mut rt);
    change(&mut rt, |s| s.cycle_step(1));
    assert!(rt.presented("step-gap").is_none());
    rt.pointer_up(end, y);
    settle(&mut rt);
    assert_eq!(stored(&mut rt), [Tap(4), Down(5), Tap(6)]);
    change(&mut rt, State::toggle_recording);
    rt.pointer_down(x, y);
    rt.pointer_move(end, y);
    settle(&mut rt);
    assert!(rt.presented("step-gap").is_none());
    rt.pointer_up(end, y);
    settle(&mut rt);
    assert_eq!(stored(&mut rt), [Tap(4), Down(5), Tap(6)]);
}
