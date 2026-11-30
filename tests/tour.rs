use otherwise_ui::{GAP, TourCursor, TourLabels, TourMove, TourPlacement, TourRect, TourSide, place_card};

const W: f32 = 1200.;
const H: f32 = 800.;
const CW: f32 = 320.;
const CH: f32 = 190.;

fn rect(x: f32, y: f32, w: f32, h: f32) -> TourRect {
    TourRect { x, y, w, h }
}

#[test]
fn cursor_moves_and_finishes() {
    let c = TourCursor { index: 0, len: 3 };
    assert_eq!(c.back(), TourMove::Stay);
    assert_eq!(c.next(), TourMove::To(1));
    let last = TourCursor { index: 2, len: 3 };
    assert!(last.is_last());
    assert_eq!(last.next(), TourMove::Finished);
    assert_eq!(last.back(), TourMove::To(1));
    assert_eq!(TourCursor { index: 0, len: 1 }.next(), TourMove::Finished);
}

#[test]
fn no_anchor_centres_the_card() {
    let (x, y, side) = place_card(None, W, H, CW, CH, TourPlacement::Auto);
    assert_eq!(side, TourSide::Center);
    assert_eq!((x, y), ((W - CW) / 2., (H - CH) / 2.));
}

#[test]
fn auto_prefers_the_right_then_below() {
    // a sidebar on the left: the card goes to its right, top aligned
    let sidebar = rect(0., 56., 232., 700.);
    let (x, y, side) = place_card(Some(sidebar), W, H, CW, CH, TourPlacement::Auto);
    assert_eq!(side, TourSide::Right);
    assert_eq!(x, 232. + GAP);
    assert_eq!(y, 56.);
    // a wide header: no room on either side, so below it
    let header = rect(0., 0., W, 56.);
    let (_, y, side) = place_card(Some(header), W, H, CW, CH, TourPlacement::Auto);
    assert_eq!(side, TourSide::Below);
    assert_eq!(y, 56. + GAP);
}

#[test]
fn a_wanted_side_is_kept_when_it_fits_and_dropped_when_not() {
    let button = rect(900., 300., 80., 32.);
    assert_eq!(place_card(Some(button), W, H, CW, CH, TourPlacement::Left).2, TourSide::Left);
    assert_eq!(place_card(Some(button), W, H, CW, CH, TourPlacement::Above).2, TourSide::Above);
    // no room on the right of a button at the right edge: falls back
    let edge = rect(1100., 300., 80., 32.);
    assert_ne!(place_card(Some(edge), W, H, CW, CH, TourPlacement::Right).2, TourSide::Right);
}

#[test]
fn the_card_stays_inside_the_window() {
    // a footer at the bottom right: above it, clamped to the right edge
    let footer_item = rect(1150., 770., 40., 24.);
    let (x, y, side) = place_card(Some(footer_item), W, H, CW, CH, TourPlacement::Auto);
    assert!(x >= GAP && x + CW <= W - GAP + 0.01, "x {x}");
    assert!(y >= GAP && y + CH <= H, "y {y}");
    assert_ne!(side, TourSide::Center);
    // a target filling the window: centred
    let all = rect(0., 0., W, H);
    assert_eq!(place_card(Some(all), W, H, CW, CH, TourPlacement::Auto).2, TourSide::Center);
}

#[test]
fn rect_grow_and_clip() {
    let r = rect(2., 2., 10., 10.).grow(6.).clip(100., 100.);
    assert_eq!(r, rect(0., 0., 18., 18.), "-4…18 clipped to 0…18");
}

#[test]
fn labels_count_steps_in_each_language() {
    assert_eq!(TourLabels::for_locale("es-CO").step(1, 5), "Paso 2 de 5");
    assert_eq!(TourLabels::for_locale("en").step(0, 3), "Step 1 of 3");
    assert_eq!(TourLabels::for_locale("pt_BR").next, "Próximo");
    assert_eq!(TourLabels::for_locale("xx").done, "Listo");
}
