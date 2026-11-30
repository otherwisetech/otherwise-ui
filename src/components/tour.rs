//! [`Tour`]: a first-run tutorial (coach marks, like Linear's or Figma's). The window dims, the
//! part of the screen a step talks about is cut out and outlined, and a small card next to it
//! says what it is: "Paso 2 de 5", a title, a line or two, **Atrás / Siguiente**, **Saltar** and
//! **Listo** on the last step. Esc skips, ← / → move, Enter goes on.
//!
//! The app owns the tour as an `Entity<Tour>`, puts it last in its root (which must be
//! `.relative()`), marks what the steps point at with [`TourAnchors::mark`], and listens to
//! [`TourEvent`]s to switch screens before a step and to remember that the tour was seen. The
//! crate keeps nothing on disk.
//!
//! ```ignore
//! // build
//! let tour = cx.new(|cx| Tour::new(steps, TourLabels::for_locale("es"), cx));
//! cx.subscribe(&tour, |this, _, ev, cx| match ev {
//!     TourEvent::Step(i) => this.show_screen_for_step(*i, cx),
//!     TourEvent::Finished | TourEvent::Skipped => this.settings.tour_seen = Some(TOUR_VERSION),
//! }).detach();
//! let anchors = tour.read(cx).anchors();
//! // render
//! sidebar.relative().child(self.anchors.mark("sidebar"));
//! root.relative().child(main).child(self.tour.clone())
//! // first launch, and the "Ver tutorial" menu item
//! self.tour.update(cx, |t, cx| t.start(window, cx));
//! ```
use super::controls::{outline_button, primary_button};
use crate::theme::theme;
use crate::tokens::{leading, radius, space, text};
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// The card's width.
pub const CARD_WIDTH: f32 = 320.;
/// What the card is assumed to measure in height when placing it (its real height varies with
/// the text; the placement keeps this much room).
pub const CARD_HEIGHT_EST: f32 = 190.;
/// Room between the cut-out and what it highlights.
pub const HOLE_PAD: f32 = 6.;
/// Room between the cut-out and the card, and between the card and the window's edge.
pub const GAP: f32 = 12.;

/// Where the card goes, relative to what the step points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TourPlacement {
    /// Right, else below, else left, else above, else centred.
    #[default]
    Auto,
    Right,
    Left,
    Below,
    Above,
}

/// One step: what it points at (an anchor id given to [`TourAnchors::mark`], or none for a
/// centred welcome / closing card), a title and a short body.
#[derive(Debug, Clone, PartialEq)]
pub struct TourStep {
    pub anchor: Option<SharedString>,
    pub title: SharedString,
    pub body: SharedString,
    pub placement: TourPlacement,
}

impl TourStep {
    /// A step pointing at `anchor`.
    pub fn new(anchor: impl Into<SharedString>, title: impl Into<SharedString>, body: impl Into<SharedString>) -> Self {
        TourStep { anchor: Some(anchor.into()), title: title.into(), body: body.into(), placement: TourPlacement::Auto }
    }

    /// A centred step (welcome, the end).
    pub fn centered(title: impl Into<SharedString>, body: impl Into<SharedString>) -> Self {
        TourStep { anchor: None, title: title.into(), body: body.into(), placement: TourPlacement::Auto }
    }

    pub fn placement(mut self, p: TourPlacement) -> Self {
        self.placement = p;
        self
    }
}

/// The tour's words (the app's i18n, or [`TourLabels::for_locale`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TourLabels {
    pub next: SharedString,
    pub back: SharedString,
    pub skip: SharedString,
    pub done: SharedString,
    /// "Paso {n} de {total}".
    pub step_of: SharedString,
}

impl TourLabels {
    /// The words in `es`, `en`, `pt` or `fr` (anything else: Spanish).
    pub fn for_locale(locale: &str) -> TourLabels {
        let (next, back, skip, done, step_of) = match locale.get(..2).unwrap_or("") {
            "en" => ("Next", "Back", "Skip tour", "Done", "Step {n} of {total}"),
            "pt" => ("Próximo", "Voltar", "Pular tour", "Pronto", "Passo {n} de {total}"),
            "fr" => ("Suivant", "Retour", "Passer la visite", "Terminé", "Étape {n} sur {total}"),
            _ => ("Siguiente", "Atrás", "Saltar tutorial", "Listo", "Paso {n} de {total}"),
        };
        TourLabels { next: next.into(), back: back.into(), skip: skip.into(), done: done.into(), step_of: step_of.into() }
    }

    /// "Paso 2 de 5" for the step at `index` (from 0).
    pub fn step(&self, index: usize, total: usize) -> String {
        self.step_of.replace("{n}", &(index + 1).to_string()).replace("{total}", &total.to_string())
    }
}

/// What the tour tells the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TourEvent {
    /// The step at this index is about to show (also the first one, on start). Switch to the
    /// screen it points at here.
    Step(usize),
    /// The user went through to the end.
    Finished,
    /// The user skipped it (Saltar, Esc).
    Skipped,
}

// ── pure logic ───────────────────────────────────────────────────────────────────────────────

/// Where the tour is: an index into `len` steps. Pure, for the tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TourCursor {
    pub index: usize,
    pub len: usize,
}

/// What moving the cursor did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TourMove {
    To(usize),
    Finished,
    Stay,
}

impl TourCursor {
    pub fn is_last(self) -> bool {
        self.index + 1 >= self.len
    }

    pub fn next(self) -> TourMove {
        if self.is_last() { TourMove::Finished } else { TourMove::To(self.index + 1) }
    }

    pub fn back(self) -> TourMove {
        if self.index == 0 { TourMove::Stay } else { TourMove::To(self.index - 1) }
    }
}

/// A rectangle in window pixels, as plain numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TourRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl TourRect {
    pub fn grow(self, by: f32) -> TourRect {
        TourRect { x: self.x - by, y: self.y - by, w: self.w + 2. * by, h: self.h + 2. * by }
    }

    /// Clipped to a `vw` × `vh` window.
    pub fn clip(self, vw: f32, vh: f32) -> TourRect {
        let (x0, y0) = (self.x.max(0.), self.y.max(0.));
        let (x1, y1) = ((self.x + self.w).min(vw), (self.y + self.h).min(vh));
        TourRect { x: x0, y: y0, w: (x1 - x0).max(0.), h: (y1 - y0).max(0.) }
    }

    fn from_bounds(b: Bounds<Pixels>) -> TourRect {
        TourRect { x: b.origin.x.as_f32(), y: b.origin.y.as_f32(), w: b.size.width.as_f32(), h: b.size.height.as_f32() }
    }
}

/// The side the card ended up on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TourSide {
    Right,
    Left,
    Below,
    Above,
    Center,
}

/// The card's top-left corner and side, for a highlighted `hole` (already grown) in a `vw` × `vh`
/// window, with the card `cw` wide and about `ch` tall. Kept inside the window by [`GAP`].
pub fn place_card(hole: Option<TourRect>, vw: f32, vh: f32, cw: f32, ch: f32, pref: TourPlacement) -> (f32, f32, TourSide) {
    let center = || (((vw - cw) / 2.).max(GAP), ((vh - ch) / 2.).max(GAP), TourSide::Center);
    let Some(h) = hole else { return center() };
    let clamp_x = |x: f32| x.min(vw - cw - GAP).max(GAP);
    let clamp_y = |y: f32| y.min(vh - ch - GAP).max(GAP);
    let fits = |side: TourSide| match side {
        TourSide::Right => h.x + h.w + GAP + cw + GAP <= vw,
        TourSide::Left => h.x - GAP - cw >= GAP,
        TourSide::Below => h.y + h.h + GAP + ch + GAP <= vh,
        TourSide::Above => h.y - GAP - ch >= GAP,
        TourSide::Center => true,
    };
    let at = |side: TourSide| match side {
        TourSide::Right => (h.x + h.w + GAP, clamp_y(h.y), side),
        TourSide::Left => (h.x - GAP - cw, clamp_y(h.y), side),
        TourSide::Below => (clamp_x(h.x), h.y + h.h + GAP, side),
        TourSide::Above => (clamp_x(h.x), h.y - GAP - ch, side),
        TourSide::Center => center(),
    };
    let wanted = match pref {
        TourPlacement::Auto => None,
        TourPlacement::Right => Some(TourSide::Right),
        TourPlacement::Left => Some(TourSide::Left),
        TourPlacement::Below => Some(TourSide::Below),
        TourPlacement::Above => Some(TourSide::Above),
    };
    if let Some(s) = wanted.filter(|s| fits(*s)) {
        return at(s);
    }
    for s in [TourSide::Right, TourSide::Below, TourSide::Left, TourSide::Above] {
        if fits(s) {
            return at(s);
        }
    }
    center()
}

// ── anchors ──────────────────────────────────────────────────────────────────────────────────

/// An anchor's bounds and the frame they were painted in.
type Painted = (Bounds<Pixels>, u64);

/// Where the marked elements were painted, shared between the app's render and the tour.
/// Clone it freely.
#[derive(Clone, Default)]
pub struct TourAnchors {
    /// id → (bounds, the frame it was painted in)
    seen: Rc<RefCell<HashMap<SharedString, Painted>>>,
    frame: Rc<Cell<u64>>,
}

impl TourAnchors {
    /// An invisible element that records its parent's bounds under `id`. Add it as a child of
    /// the element a step points at; that element must be `.relative()`.
    pub fn mark(&self, id: impl Into<SharedString>) -> impl IntoElement {
        let (seen, frame, id) = (self.seen.clone(), self.frame.clone(), id.into());
        canvas(
            move |bounds, _, _| {
                seen.borrow_mut().insert(id, (bounds, frame.get()));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
}

// ── the tour ─────────────────────────────────────────────────────────────────────────────────

/// The tour's state and its overlay. Render the entity last in the app's `.relative()` root;
/// it draws nothing while closed.
pub struct Tour {
    steps: Vec<TourStep>,
    labels: TourLabels,
    index: usize,
    open: bool,
    anchors: TourAnchors,
    focus: FocusHandle,
    restore_focus: Option<FocusHandle>,
    last_hole: Option<TourRect>,
}

impl EventEmitter<TourEvent> for Tour {}

impl Tour {
    pub fn new(steps: Vec<TourStep>, labels: TourLabels, cx: &mut Context<Self>) -> Self {
        Tour { steps, labels, index: 0, open: false, anchors: TourAnchors::default(), focus: cx.focus_handle(), restore_focus: None, last_hole: None }
    }

    /// The anchors to [`TourAnchors::mark`] elements with.
    pub fn anchors(&self) -> TourAnchors {
        self.anchors.clone()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn steps(&self) -> &[TourStep] {
        &self.steps
    }

    /// Replaces the steps (another language, another set) and closes the tour.
    pub fn set_steps(&mut self, steps: Vec<TourStep>, labels: TourLabels, cx: &mut Context<Self>) {
        self.steps = steps;
        self.labels = labels;
        self.open = false;
        cx.notify();
    }

    /// Opens the tour on its first step and takes the keyboard.
    pub fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.steps.is_empty() {
            return;
        }
        self.restore_focus = window.focused(cx);
        self.open = true;
        self.go(0, window, cx);
        window.focus(&self.focus, cx);
    }

    fn cursor(&self) -> TourCursor {
        TourCursor { index: self.index, len: self.steps.len() }
    }

    fn go(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.index = index.min(self.steps.len().saturating_sub(1));
        self.last_hole = None;
        cx.emit(TourEvent::Step(self.index));
        // the app may switch screens on this event: draw again once the anchor is painted
        let me = cx.entity_id();
        window.on_next_frame(move |_, cx| cx.notify(me));
        cx.notify();
    }

    pub fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.cursor().next() {
            TourMove::To(i) => self.go(i, window, cx),
            TourMove::Finished => self.close(TourEvent::Finished, window, cx),
            TourMove::Stay => {}
        }
    }

    pub fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let TourMove::To(i) = self.cursor().back() {
            self.go(i, window, cx);
        }
    }

    pub fn skip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close(TourEvent::Skipped, window, cx);
    }

    fn close(&mut self, ev: TourEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        if let Some(f) = self.restore_focus.take() {
            window.focus(&f, cx);
        }
        cx.emit(ev);
        cx.notify();
    }
}

impl Render for Tour {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // anchors painted from here on belong to the next frame
        let painted = self.anchors.frame.get();
        self.anchors.frame.set(painted + 1);
        if !self.open || self.steps.is_empty() {
            return div().id("otherwise-tour");
        }
        let t = theme(cx);
        let step = self.steps[self.index].clone();
        let (len, index, last) = (self.steps.len(), self.index, self.cursor().is_last());
        let vp = window.viewport_size();
        let (vw, vh) = (vp.width.as_f32(), vp.height.as_f32());

        let seen = self.anchors.seen.borrow().get(step.anchor.as_deref().unwrap_or("")).filter(|(_, at)| *at == painted).map(|(b, _)| *b);
        let hole = seen.map(|b| TourRect::from_bounds(b).grow(HOLE_PAD).clip(vw, vh)).filter(|r| r.w > 0. && r.h > 0.);
        if hole != self.last_hole {
            // it moved (a screen switch, a resize): settle on the next frame
            self.last_hole = hole;
            window.request_animation_frame();
        }
        let (cx_, cy_, _) = place_card(hole, vw, vh, CARD_WIDTH, CARD_HEIGHT_EST, step.placement);

        let shade = |x: f32, y: f32, w: f32, h: f32| div().absolute().left(px(x)).top(px(y)).w(px(w.max(0.))).h(px(h.max(0.))).bg(t.backdrop);
        let mut layer = div().id("otherwise-tour").absolute().inset_0().occlude();
        layer = match hole {
            None => layer.child(shade(0., 0., vw, vh)),
            Some(h) => layer
                .child(shade(0., 0., vw, h.y))
                .child(shade(0., h.y + h.h, vw, vh - h.y - h.h))
                .child(shade(0., h.y, h.x, h.h))
                .child(shade(h.x + h.w, h.y, vw - h.x - h.w, h.h))
                .child(div().absolute().left(px(h.x)).top(px(h.y)).w(px(h.w)).h(px(h.h)).rounded(px(radius::BANNER)).border_2().border_color(t.accent)),
        };

        let dots =
            div().flex().gap(px(space::S2)).children((0..len).map(|i| div().h(px(6.)).w(px(if i == index { 16. } else { 6. })).rounded_full().bg(if i == index { t.accent } else { t.border_strong })));
        let buttons = div()
            .flex()
            .items_center()
            .gap(px(space::S4))
            .when(!last, |d| {
                d.child(
                    div()
                        .id("otherwise-tour-skip")
                        .text_size(px(text::SMALL))
                        .text_color(t.ink_muted)
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .child(self.labels.skip.clone())
                        .on_click(cx.listener(|this, _, w, cx| this.skip(w, cx))),
                )
            })
            .child(div().flex_1())
            .when(index > 0, |d| d.child(outline_button(&t, "otherwise-tour-back").child(self.labels.back.clone()).on_click(cx.listener(|this, _, w, cx| this.back(w, cx)))))
            .child(primary_button(&t, "otherwise-tour-next").child(if last { self.labels.done.clone() } else { self.labels.next.clone() }).on_click(cx.listener(|this, _, w, cx| this.next(w, cx))));
        let card = div()
            .absolute()
            .left(px(cx_))
            .top(px(cy_))
            .w(px(CARD_WIDTH))
            .flex()
            .flex_col()
            .gap(px(space::S5))
            .p(px(space::S8))
            .rounded(px(radius::CARD))
            .border_1()
            .border_color(t.border)
            .bg(t.surface)
            .text_color(t.ink)
            .shadow_lg()
            .child(div().flex().items_center().justify_between().child(div().text_size(px(text::CAPTION)).text_color(t.ink_muted).child(self.labels.step(index, len))).child(dots))
            .child(div().text_size(px(text::HEADING)).font_weight(FontWeight::SEMIBOLD).child(step.title))
            .child(div().text_size(px(text::BODY)).line_height(px(leading::BODY)).text_color(t.ink_muted).child(step.body))
            .child(buttons);

        layer
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, w, cx| match ev.keystroke.key.as_str() {
                "escape" => this.skip(w, cx),
                "right" | "enter" => this.next(w, cx),
                "left" => this.back(w, cx),
                _ => {}
            }))
            .child(card)
    }
}
