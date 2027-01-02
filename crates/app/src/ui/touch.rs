//! Which way a finger goes: a page of rows scrolls up and down, a row sideways.
//!
//! egui gives a drag to the topmost thing that takes one at the moment the finger comes down, which
//! over a row is the row, before anybody knows which way the finger will go. Here the drag waits
//! until the finger has travelled the slop, and then goes to the row or to the page for the rest of
//! the gesture. egui's own momentum and rubber band stay as they are.
//!
//! A page names itself with [`page`] and a row with [`row`] after showing, [`begin`] decides at the
//! start of every frame and [`prepare`] runs on the raw input before it. Only where [`super::TOUCH`]
//! says that a finger is what moves things.

use eframe::egui::scroll_area::{ScrollAreaOutput, State};
use eframe::egui::{
    Context, Event, Id, LayerId, Modifiers, PointerButton, Pos2, RawInput, Rect, TouchDeviceId,
    TouchId, TouchPhase, Ui, Vec2, vec2,
};

/// Sideways only when clearly so: what is in doubt scrolls the page, which is what one does most.
const SIDEWAYS: f32 = 1.2;
/// Slower than this in points per second is standing still.
const COASTING: f32 = 40.0;

#[derive(Clone, Copy, PartialEq)]
enum Axis {
    UpDown,
    Sideways,
}

#[derive(Clone, Copy)]
struct Area {
    id: Id,
    axis: Axis,
    rect: Rect,
    layer: LayerId,
}

impl Area {
    /// What egui calls the part of a scroll area that is dragged.
    fn drag(&self) -> Id {
        self.id.with("area")
    }
}

#[derive(Clone, Copy, Default)]
enum Gesture {
    #[default]
    None,
    /// The finger is down on a row and hasn't travelled far enough to tell.
    Open {
        origin: Pos2,
        row: Id,
        page: Option<Id>,
    },
}

#[derive(Clone, Default)]
struct Touch {
    /// How far a finger pulled a page up or down in this frame.
    scrolled: f32,
    /// The areas shown in this frame, and in the one before.
    now: Vec<Area>,
    last: Vec<Area>,
    gesture: Gesture,
    /// Where something is still moving by itself.
    coasting: Vec<Rect>,
    /// Input that waits for the next frame, and in how many frames egui has seen the finger.
    later: Vec<Event>,
    seen: u8,
}

fn memory() -> Id {
    Id::unique("touch-scroll")
}

/// A drag that moves nothing, while the direction is still open.
fn held() -> Id {
    Id::unique("touch-scroll-held")
}

fn with<T>(ctx: &Context, f: impl FnOnce(&mut Touch) -> T) -> T {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Touch>(memory())))
}

fn add<R>(ui: &Ui, out: &ScrollAreaOutput<R>, axis: Axis) {
    // Nothing would ever empty the list where nothing begins a frame.
    if !(super::TOUCH || cfg!(test)) {
        return;
    }
    // What egui calls the height of a row is the room that was left below it: all of the screen
    // for the first one and nothing for one further down the page. A row is as high as what is
    // in it.
    let rect = match axis {
        Axis::UpDown => out.inner_rect,
        Axis::Sideways => Rect::from_min_size(
            out.inner_rect.min,
            vec2(out.inner_rect.width(), out.content_size.y),
        ),
    };
    let area = Area {
        id: out.id,
        axis,
        rect,
        layer: ui.layer_id(),
    };
    with(ui.ctx(), |t| t.now.push(area));
}

/// A page that scrolls up and down.
pub fn page<R>(ui: &Ui, out: &ScrollAreaOutput<R>) {
    add(ui, out, Axis::UpDown);
}

/// A row on a page that scrolls sideways.
pub fn row<R>(ui: &Ui, out: &ScrollAreaOutput<R>) {
    add(ui, out, Axis::Sideways);
}

/// Where the page and the row under a finger stand as it comes down, for the emulator test to
/// read in the log while somebody is measuring.
fn log_places(ctx: &Context, areas: &[Area], at: Pos2) {
    let under = |axis: Axis| {
        (areas.iter())
            .filter(|a| a.axis == axis && a.rect.contains(at))
            .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()))
            .and_then(|a| State::load(ctx, a.id))
            .map(|s| s.clamped_offset())
    };
    let page = under(Axis::UpDown).map_or(-1.0, |o| o.y);
    let row = under(Axis::Sideways).map_or(-1.0, |o| o.x);
    log::info!("touch: page={page:.0} row={row:.0}");
}

/// How far a finger pulled a page in this frame, downwards counting up.
pub fn scrolled(ctx: &Context) -> f32 {
    with(ctx, |t| t.scrolled)
}

/// How far a finger may move and still tap, and how long until it is holding: as Android has it.
pub fn install(ctx: &Context) {
    ctx.options_mut(|o| {
        o.input_options.max_click_dist = 8.0;
        o.input_options.max_click_duration = 0.5;
    });
}

/// Before egui reads the input of a frame.
pub fn prepare(ctx: &Context, raw: &mut RawInput) {
    // egui only lets areas be dragged once it knows of a touch screen, which would lose the
    // first swipe after the start.
    if !ctx.input(|i| i.has_touch_screen()) {
        raw.events.push(Event::Touch {
            device_id: TouchDeviceId(0),
            id: TouchId(0),
            phase: TouchPhase::Cancel,
            pos: Pos2::ZERO,
            force: None,
        });
    }
    last_stretch(raw);
    spread(ctx, raw);
    let_go(ctx, raw);
    // A finger that stops what is still moving doesn't also press what is under it. egui has no
    // way to say so but by the finger having moved too far for a click.
    let coasting = with(ctx, |t| t.coasting.clone());
    if coasting.is_empty() {
        return;
    }
    let press = raw.events.iter().position(|e| {
        matches!(e, Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. }
            if coasting.iter().any(|r| r.contains(*pos)))
    });
    if let Some(i) = press
        && let Event::PointerButton { pos, .. } = raw.events[i]
    {
        let away = pos + vec2(0.0, 1000.0);
        raw.events.splice(
            i + 1..i + 1,
            [Event::PointerMoved(away), Event::PointerMoved(pos)],
        );
    }
}

/// Where a finger lifts can lie further on than where it last moved: Android puts the rest of the
/// way into the lifting when the app is busy, and egui-winit lets go where the last move was. That
/// rest is most of a quick flick, so it is moved first.
fn last_stretch(raw: &mut RawInput) {
    let mut i = 0;
    while i + 1 < raw.events.len() {
        if let Event::Touch {
            phase: TouchPhase::End,
            pos: lifted,
            ..
        } = raw.events[i]
            && let Event::PointerButton {
                pos,
                pressed: false,
                ..
            } = &mut raw.events[i + 1]
            && *pos != lifted
        {
            *pos = lifted;
            raw.events.insert(i, Event::PointerMoved(lifted));
            i += 2;
        }
        i += 1;
    }
}

/// egui drags what a finger has been on for a frame before it moves, and judges how fast it was
/// from where it was in at least three of them. A flick that a busy frame brings all at once
/// would be lost, so what comes too close together is handed over one frame after the other.
fn spread(ctx: &Context, raw: &mut RawInput) {
    let (mut events, mut seen) = with(ctx, |t| (std::mem::take(&mut t.later), t.seen));
    events.append(&mut raw.events);
    let slop = ctx.options(|o| o.input_options.max_click_dist);
    let mut origin = ctx.input(|i| {
        i.pointer
            .press_origin()
            .filter(|_| i.pointer.primary_down())
    });
    let (mut press, mut release, mut far) = (None, None, false);
    for (i, event) in events.iter().enumerate() {
        match event {
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                ..
            } => {
                if *pressed {
                    (origin, press, far) = (Some(*pos), Some(i), false);
                } else {
                    far |= origin.is_some_and(|o| o.distance(*pos) > slop);
                    release = Some((i, *pos));
                    break;
                }
            }
            Event::PointerMoved(pos) => far |= origin.is_some_and(|o| o.distance(*pos) > slop),
            _ => {}
        }
    }
    let first_move = |from: usize, to: usize| {
        (events[from..to].iter())
            .position(|e| matches!(e, Event::PointerMoved(_)))
            .map(|i| from + i)
    };
    // Where the events of this frame end. A tap is left as it is.
    let mut cut = None;
    if far && let Some(press) = press {
        // The finger comes down first: nothing of the gesture in the same frame.
        let moves = first_move(press + 2, events.len()).is_some();
        cut = (moves || release.is_some()).then_some(press + 1);
    } else if far && let Some((release, at)) = release {
        match first_move(0, release) {
            Some(i) => cut = Some(i + 1),
            // Let go only after it was seen often enough to tell how fast it was.
            None if seen < 3 => {
                events.insert(0, Event::PointerMoved(at));
                cut = Some(1);
            }
            None => {}
        }
    }
    if let Some(cut) = cut {
        let later = events.split_off(cut);
        with(ctx, |t| t.later = later);
        ctx.request_repaint();
    }
    // One frame counts once, however much it brings.
    if events
        .iter()
        .any(|e| matches!(e, Event::PointerButton { pressed: true, .. }))
    {
        seen = 1;
    } else if events.iter().any(|e| matches!(e, Event::PointerMoved(_))) {
        seen = seen.saturating_add(1);
    }
    with(ctx, |t| t.seen = seen);
    raw.events = events;
}

/// A touch that Android takes back, as for its gesture from the edge, only ends for egui once
/// the button that stands for it is released: else the finger would stay down on what it dragged.
/// Released after a way away and back, so that it isn't a click.
fn let_go(ctx: &Context, raw: &mut RawInput) {
    // egui-winit says the pointer is gone right after, for the one finger that is the pointer.
    let cancelled = raw.events.windows(2).position(|w| {
        matches!(
            w,
            [
                Event::Touch {
                    phase: TouchPhase::Cancel,
                    ..
                },
                Event::PointerGone
            ]
        )
    });
    let Some(i) = cancelled else {
        return;
    };
    let down = ctx.input(|i| i.pointer.primary_down())
        || raw.events[..i]
            .iter()
            .any(|e| matches!(e, Event::PointerButton { pressed: true, .. }));
    let Event::Touch { pos, .. } = raw.events[i] else {
        return;
    };
    if !down {
        return;
    }
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let away = Event::PointerMoved(pos + vec2(0.0, 1000.0));
    let back = Event::PointerMoved(pos);
    // The second press forgets how fast the finger was, so that nothing flies on.
    let ended = [
        away.clone(),
        back.clone(),
        button(false),
        button(true),
        away,
        back,
        button(false),
    ];
    raw.events.splice(i + 1..i + 1, ended);
}

/// At the start of a frame, before anything is shown.
pub fn begin(ctx: &Context) {
    let slop = ctx.options(|o| o.input_options.max_click_dist);
    let (pressed, down, at, origin) = ctx.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.latest_pos(),
            i.pointer.press_origin(),
        )
    });
    let dragged = ctx.dragged_id();
    let (areas, mut gesture) = with(ctx, |t| {
        t.last = std::mem::take(&mut t.now);
        (t.last.clone(), t.gesture)
    });
    let speed = |a: &Area| State::load(ctx, a.id).map_or(Vec2::ZERO, |s| s.velocity());
    let moving = |a: &&Area| speed(a).length() > COASTING;

    if pressed && let Some(origin) = origin {
        gesture = Gesture::None;
        if crate::perf::wanted() {
            log_places(ctx, &areas, origin);
        }
        let caught = areas
            .iter()
            .filter(|a| a.rect.contains(origin))
            .find(moving);
        let under = dragged.and_then(|d| areas.iter().find(|a| a.drag() == d));
        if let Some(a) = caught {
            ctx.set_dragged_id(a.drag());
        } else if let Some(row) = under.filter(|a| a.axis == Axis::Sideways) {
            // The smallest page around the row, on the same layer.
            let page = (areas.iter())
                .filter(|a| a.axis == Axis::UpDown && a.layer == row.layer)
                .filter(|a| a.rect.contains(origin))
                .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()));
            gesture = Gesture::Open {
                origin,
                row: row.drag(),
                page: page.map(Area::drag),
            };
            ctx.set_dragged_id(held());
        }
    }
    if let Gesture::Open { origin, row, page } = gesture {
        // A long press lets go by itself.
        if !down || (!pressed && dragged != Some(held())) {
            gesture = Gesture::None;
        } else if let Some(at) = at
            && (at - origin).length() > slop
        {
            let way = at - origin;
            if way.x.abs() > way.y.abs() * SIDEWAYS {
                ctx.set_dragged_id(row);
            } else if let Some(page) = page {
                ctx.set_dragged_id(page);
            }
            gesture = Gesture::None;
        }
    }

    let coasting = areas.iter().filter(moving).map(|a| a.rect).collect();
    let pulled = ctx
        .dragged_id()
        .is_some_and(|d| (areas.iter()).any(|a| a.axis == Axis::UpDown && a.drag() == d));
    let scrolled = if pulled {
        ctx.input(|i| i.pointer.delta().y)
    } else {
        0.0
    };
    with(ctx, |t| {
        t.gesture = gesture;
        t.coasting = coasting;
        t.scrolled = scrolled;
    });
}

#[cfg(test)]
mod tests {
    use eframe::egui::{
        self, Context, Id, Pos2, RawInput, Rect, ScrollArea, Sense, TouchPhase, Ui, pos2, vec2,
    };

    use crate::drive::finger;

    const SCREEN: egui::Vec2 = vec2(393.0, 800.0);

    /// A page of twelve rows of covers, as Home is built.
    struct Page {
        ctx: Context,
        time: f64,
        /// How long a frame takes.
        step: f64,
        page: Id,
        rows: Vec<Id>,
        clicks: usize,
    }

    impl Page {
        fn new() -> Self {
            let mut p = Self {
                ctx: Context::default(),
                time: 0.0,
                step: 1.0 / 60.0,
                page: Id::NULL,
                rows: Vec::new(),
                clicks: 0,
            };
            p.frame(vec![]);
            p.frame(vec![]);
            p
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            self.time += self.step;
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            super::prepare(&self.ctx, &mut input);
            let (mut page, mut rows, mut clicks) = (Id::NULL, Vec::new(), 0);
            self.ctx
                .run_ui(input, |ui| {
                    super::begin(ui.ctx());
                    build(ui, &mut page, &mut rows, &mut clicks);
                })
                .textures_delta
                .clear();
            (self.page, self.rows) = (page, rows);
            self.clicks += clicks;
        }

        /// A finger from `from` to `to` in `frames` frames, then time to come to rest.
        fn swipe(&mut self, from: Pos2, to: Pos2, frames: usize) {
            self.frame(finger(TouchPhase::Start, from));
            for i in 1..=frames {
                let at = from.lerp(to, i as f32 / frames as f32);
                self.frame(finger(TouchPhase::Move, at));
            }
            self.frame(finger(TouchPhase::End, to));
            self.rest();
        }

        fn rest(&mut self) {
            for _ in 0..240 {
                self.frame(vec![]);
            }
        }

        fn tap(&mut self, at: Pos2) {
            self.frame(finger(TouchPhase::Start, at));
            self.frame(finger(TouchPhase::End, at));
            self.frame(vec![]);
        }

        fn offset(&self, id: Id) -> egui::Vec2 {
            egui::scroll_area::State::load(&self.ctx, id).map_or_default(|s| s.clamped_offset())
        }

        fn down(&self) -> f32 {
            self.offset(self.page).y
        }

        fn along(&self, row: usize) -> f32 {
            self.offset(self.rows[row]).x
        }
    }

    fn build(ui: &mut Ui, page: &mut Id, rows: &mut Vec<Id>, clicks: &mut usize) {
        let out = ScrollArea::vertical().id_salt("page").show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            for row in 0..12 {
                let out = ScrollArea::horizontal()
                    .id_salt(("row", row))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for _ in 0..12 {
                                let (_, r) =
                                    ui.allocate_exact_size(vec2(120.0, 180.0), Sense::click());
                                *clicks += usize::from(r.clicked());
                            }
                        });
                    });
                super::row(ui, &out);
                rows.push(out.id);
            }
        });
        super::page(ui, &out);
        *page = out.id;
    }

    /// In the middle of the second row.
    const ON_ROW: Pos2 = pos2(200.0, 300.0);

    #[test]
    fn up_and_down_over_a_row_moves_the_page() {
        let mut p = Page::new();
        p.swipe(ON_ROW, ON_ROW - vec2(6.0, 150.0), 10);
        assert!(p.down() > 100.0, "page {}", p.down());
        assert_eq!(p.along(1), 0.0);
        assert_eq!(p.clicks, 0);
    }

    #[test]
    fn sideways_over_a_row_moves_the_row_only() {
        let mut p = Page::new();
        p.swipe(ON_ROW, ON_ROW - vec2(150.0, 6.0), 10);
        assert!(p.along(1) > 100.0, "row {}", p.along(1));
        assert_eq!((p.down(), p.along(0), p.clicks), (0.0, 0.0, 0));
    }

    #[test]
    fn a_diagonal_goes_one_way_only() {
        // Half and half is the page's.
        let mut p = Page::new();
        p.swipe(ON_ROW, ON_ROW - vec2(110.0, 110.0), 10);
        assert!(
            p.down() > 60.0 && p.along(1) == 0.0,
            "{} {}",
            p.down(),
            p.along(1)
        );
        // Clearly more sideways than not is the row's.
        let mut p = Page::new();
        p.swipe(ON_ROW, ON_ROW - vec2(120.0, 70.0), 10);
        assert!(
            p.along(1) > 60.0 && p.down() == 0.0,
            "{} {}",
            p.along(1),
            p.down()
        );
    }

    #[test]
    fn the_way_chosen_stays_for_the_whole_gesture() {
        let mut p = Page::new();
        p.frame(finger(TouchPhase::Start, ON_ROW));
        for i in 1..=4 {
            p.frame(finger(
                TouchPhase::Move,
                ON_ROW - vec2(0.0, 12.0 * i as f32),
            ));
        }
        // Now far to the side: still the page.
        for i in 1..=6 {
            let at = ON_ROW - vec2(30.0 * i as f32, 48.0);
            p.frame(finger(TouchPhase::Move, at));
        }
        p.frame(finger(TouchPhase::End, ON_ROW - vec2(180.0, 48.0)));
        p.rest();
        assert!(
            p.down() > 20.0 && p.along(1) == 0.0,
            "{} {}",
            p.down(),
            p.along(1)
        );
        assert_eq!(p.clicks, 0);
    }

    #[test]
    fn a_fast_swipe_carries_on() {
        let mut p = Page::new();
        p.swipe(pos2(200.0, 600.0), pos2(200.0, 450.0), 4);
        assert!(p.down() > 200.0, "page {}", p.down());
        let mut p = Page::new();
        p.swipe(ON_ROW, ON_ROW - vec2(120.0, 0.0), 4);
        assert!(p.along(1) > 180.0, "row {}", p.along(1));
    }

    #[test]
    fn at_either_end_of_a_row_nothing_else_moves() {
        let mut p = Page::new();
        p.swipe(ON_ROW, ON_ROW + vec2(150.0, 4.0), 8);
        assert_eq!((p.along(1), p.down(), p.clicks), (0.0, 0.0, 0));
        for _ in 0..6 {
            p.swipe(pos2(330.0, 300.0), pos2(40.0, 300.0), 5);
        }
        let end = p.along(1);
        p.swipe(pos2(330.0, 300.0), pos2(40.0, 300.0), 5);
        assert_eq!((p.along(1), p.down(), p.clicks), (end, 0.0, 0));
        // And the page still moves from there.
        p.swipe(ON_ROW, ON_ROW - vec2(0.0, 120.0), 8);
        assert!(p.down() > 80.0);
    }

    #[test]
    fn one_row_after_another() {
        let mut p = Page::new();
        for (row, y) in [(0, 100.0), (1, 300.0), (2, 480.0), (3, 660.0)] {
            p.swipe(pos2(300.0, y), pos2(120.0, y), 8);
            assert!(p.along(row) > 100.0, "row {row}: {}", p.along(row));
        }
        assert_eq!(p.down(), 0.0);
        let mut last = 0.0;
        for _ in 0..4 {
            p.swipe(pos2(200.0, 600.0), pos2(200.0, 500.0), 12);
            assert!(p.down() > last + 50.0, "page {} after {last}", p.down());
            last = p.down();
        }
        assert_eq!(p.clicks, 0);
    }

    #[test]
    fn a_tap_clicks_and_a_wobbly_one_too() {
        let mut p = Page::new();
        p.tap(pos2(60.0, 100.0));
        assert_eq!(p.clicks, 1);
        p.swipe(pos2(60.0, 100.0), pos2(63.0, 102.0), 2);
        assert_eq!((p.clicks, p.down()), (2, 0.0));
    }

    #[test]
    fn a_finger_stops_what_moves_without_pressing_it() {
        let mut p = Page::new();
        let from = pos2(200.0, 600.0);
        p.frame(finger(TouchPhase::Start, from));
        for i in 1..=4 {
            p.frame(finger(TouchPhase::Move, from - vec2(0.0, 40.0 * i as f32)));
        }
        p.frame(finger(TouchPhase::End, from - vec2(0.0, 160.0)));
        for _ in 0..4 {
            p.frame(vec![]);
        }
        // On a card of a row, while the page rolls.
        p.tap(pos2(60.0, 300.0));
        let stopped = p.down();
        p.rest();
        assert_eq!(p.clicks, 0);
        assert!(
            p.down() - stopped < 3.0,
            "rolled on: {stopped} to {}",
            p.down()
        );
        // And from rest the next tap counts again.
        p.tap(pos2(60.0, 300.0));
        assert_eq!(p.clicks, 1);
    }

    #[test]
    fn a_cancelled_finger_is_let_go() {
        // Android takes a touch back, for its own gesture from the edge.
        let mut p = Page::new();
        p.frame(finger(TouchPhase::Start, ON_ROW));
        for i in 1..=4 {
            p.frame(finger(
                TouchPhase::Move,
                ON_ROW - vec2(20.0 * i as f32, 0.0),
            ));
        }
        p.frame(finger(TouchPhase::Cancel, ON_ROW - vec2(80.0, 0.0)));
        p.rest();
        let row = p.along(1);
        // Where the finger left it, not flung on.
        assert!(row > 40.0 && row < 90.0, "row {row}");
        assert_eq!(p.clicks, 0);
        p.swipe(ON_ROW, ON_ROW - vec2(0.0, 150.0), 10);
        assert!(p.down() > 100.0, "page {}", p.down());
        assert_eq!((p.along(1), p.clicks), (row, 0));
        // The other way around: the page was cancelled, and a row is next.
        p.swipe(ON_ROW, ON_ROW + vec2(0.0, 150.0), 10);
        p.frame(finger(TouchPhase::Start, ON_ROW));
        for i in 1..=4 {
            p.frame(finger(
                TouchPhase::Move,
                ON_ROW - vec2(0.0, 20.0 * i as f32),
            ));
        }
        p.frame(finger(TouchPhase::Cancel, ON_ROW - vec2(0.0, 80.0)));
        p.rest();
        let (down, row) = (p.down(), p.along(1));
        // Still on the second row, which the page has moved up a little.
        let on = ON_ROW - vec2(0.0, down);
        p.swipe(on, on - vec2(150.0, 0.0), 10);
        assert!(p.along(1) > row + 100.0, "row {} after {row}", p.along(1));
        assert_eq!((p.down(), p.clicks), (down, 0));
    }

    /// The row of covers the app really uses, on a page: a finger on it while it still rolls
    /// stops it, and presses nothing.
    #[test]
    fn a_rolling_row_of_the_app_is_stopped_without_a_click() {
        let ctx = Context::default();
        crate::theme::install(&ctx);
        let mut time = 0.0;
        let clicks = std::cell::Cell::new(0);
        let mut frame = |events: Vec<egui::Event>| {
            time += 1.0 / 60.0;
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
                time: Some(time),
                events,
                ..Default::default()
            };
            super::prepare(&ctx, &mut input);
            ctx.run_ui(input, |ui| {
                super::begin(ui.ctx());
                // The row lies further down than the screen is tall, and the page has come to it.
                let area = ScrollArea::vertical().id_salt("page");
                let out = area.vertical_scroll_offset(800.0).show(ui, |ui| {
                    ui.add_space(900.0);
                    crate::ui::widgets::shelf(ui, "Row", 180.0, 120.0, 40, |ui, _| {
                        let (_, r) = ui.allocate_exact_size(vec2(120.0, 180.0), Sense::click());
                        clicks.set(clicks.get() + usize::from(r.clicked()));
                    });
                    ui.add_space(900.0);
                });
                super::page(ui, &out);
            })
            .textures_delta
            .clear();
        };
        for _ in 0..3 {
            frame(vec![]);
        }
        let on = pos2(330.0, 250.0);
        frame(finger(TouchPhase::Start, on));
        for i in 1..=4 {
            frame(finger(TouchPhase::Move, on - vec2(50.0 * i as f32, 0.0)));
        }
        frame(finger(TouchPhase::End, on - vec2(200.0, 0.0)));
        for _ in 0..4 {
            frame(vec![]);
        }
        frame(finger(TouchPhase::Start, on));
        frame(finger(TouchPhase::End, on));
        for _ in 0..60 {
            frame(vec![]);
        }
        assert_eq!(clicks.get(), 0);
    }

    /// What egui-winit hands on when Android puts the rest of a flick into the lifting of the
    /// finger: the release still where the last move was.
    #[test]
    fn the_way_that_comes_with_lifting_the_finger_counts() {
        let from = pos2(200.0, 600.0);
        for at in [from, ON_ROW] {
            let mut p = Page::new();
            p.step = 0.07;
            p.frame(finger(TouchPhase::Start, at));
            let moved = at - vec2(0.0, 16.0);
            p.frame(finger(TouchPhase::Move, moved));
            let mut lift = finger(TouchPhase::End, moved);
            let Some(egui::Event::Touch { pos, .. }) = lift.first_mut() else {
                unreachable!()
            };
            *pos = at - vec2(0.0, 110.0);
            p.frame(lift);
            p.rest();
            assert!(
                p.down() > 80.0 && p.clicks == 0,
                "{} {}",
                p.down(),
                p.clicks
            );
        }
    }

    /// A busy frame can bring a whole flick at once, or all of it after the finger came down.
    #[test]
    fn a_flick_within_one_frame_still_rolls() {
        let from = pos2(200.0, 600.0);
        let flick = |to: Pos2| {
            let mut events = finger(TouchPhase::Start, from);
            events.extend(finger(TouchPhase::Move, from.lerp(to, 0.5)));
            events.extend(finger(TouchPhase::Move, to));
            events.extend(finger(TouchPhase::End, to));
            events
        };
        let mut p = Page::new();
        p.frame(flick(from - vec2(0.0, 150.0)));
        p.rest();
        assert!(
            p.down() > 200.0 && p.clicks == 0,
            "{} {}",
            p.down(),
            p.clicks
        );

        let mut p = Page::new();
        let mut late = flick(from - vec2(0.0, 150.0));
        let came_down: Vec<_> = late.drain(..3).collect();
        p.frame(came_down);
        p.frame(late);
        p.rest();
        assert!(
            p.down() > 200.0 && p.clicks == 0,
            "{} {}",
            p.down(),
            p.clicks
        );

        // A tap that comes at once is still one.
        let mut p = Page::new();
        let mut tap = finger(TouchPhase::Start, pos2(60.0, 100.0));
        tap.extend(finger(TouchPhase::End, pos2(60.0, 100.0)));
        p.frame(tap);
        p.frame(vec![]);
        assert_eq!(p.clicks, 1);
    }
}
