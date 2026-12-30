//! Moving along the Timeline never changes its zoom by accident.
//!
//! The framework zooms by a plain wheel over the ruler, and on a long sequence most of the zoom bar's short thumb is a
//! zoom handle, so a drag meant to move the view zooms far out. Here the wheel over the ruler moves in time as it does
//! over the tracks (when the wheel scrolls time), and a short thumb moves the view wherever it is held, or from just
//! beside it. Zooming stays on Alt+wheel, the keys and the handles of a longer thumb.
//!
//! A drag with the wheel button moves the Timeline from anywhere on it: the framework gave it to the line between two
//! tracks, whose height it changed, and to nothing over the ruler and the track headers.

use craft::behavior::ScrollSpan;
use craft::timeline::time::VIEW_EXTENT_PAST_END;
use craft::timeline::ui::TimeAxis;
use egui::{Context, Event, LayerId, Plugin, PointerButton, Pos2, RawInput, Rect, ViewportId};
use filmcraft_time::Tick;

use crate::state::TimelineView;

/// The zoom bar's height at the Timeline's bottom edge, the shortest thumb the framework draws, and the length to hold a
/// shorter thumb by: below it, there is no room for zoom handles.
const BAR: f32 = 16.0;
const SHORTEST: f32 = 16.0;
const HELD: f32 = 40.0;

/// What the last drawn Timeline showed.
#[derive(Clone, Copy)]
struct Shown {
    viewport: ViewportId,
    layer: LayerId,
    /// The ruler, when the plain wheel scrolls time.
    ruler: Option<Rect>,
    /// Where a short thumb is held, and the x that moves it.
    thumb: Option<(Rect, f32)>,
    /// The times, from the ruler to the zoom bar; the tracks with their headers; and where the sounds start.
    times: Rect,
    tracks: Rect,
    sounds: f32,
}

/// Which tracks a drag with the wheel button scrolls up and down.
#[derive(Clone, Copy)]
enum Pane {
    /// From the ruler: none.
    Neither,
    Videos,
    Sounds,
}

#[derive(Default)]
struct Travel {
    shown: Option<Shown>,
    pointer: Option<Pos2>,
    /// How far the pointer is moved while it holds the thumb.
    held: Option<f32>,
    /// The running drag with the wheel button: the tracks it began on and its last point.
    drag: Option<(Pane, Pos2)>,
    /// How far it went since the Timeline was last drawn, for times, videos and sounds.
    moved: (f32, f32, f32),
}

/// Registers the watcher, after the runtime: it sees injected input too.
pub(crate) fn install(ctx: &Context) {
    ctx.add_plugin(Travel::default());
}

/// Before the Timeline draws a sequence that ends at `end`: moves `view` as far as the wheel button dragged it. The
/// tracks keep themselves within their own range.
pub(crate) fn apply(ctx: &Context, view: &mut TimelineView, end: Tick) {
    let travel = ctx.plugin_or_default::<Travel>();
    let mut travel = travel.lock();
    let Some(shown) = travel.shown.filter(|shown| shown.viewport == ctx.viewport_id()) else { return };
    let (times, videos, sounds) = std::mem::take(&mut travel.moved);
    if times != 0.0 {
        view.time.scroll_by(-times, end, shown.times.width());
    }
    // The videos count from the last one up, the sounds from the first one down.
    view.v_scroll = (view.v_scroll + videos).max(0.0);
    view.a_scroll = (view.a_scroll - sounds).max(0.0);
}

/// From the Timeline once drawn in `area`, whose times start at `left`, whose tracks start at `top` and whose sounds
/// start at `sounds`.
pub(crate) fn shown(ui: &egui::Ui, area: Rect, (left, top, sounds): (f32, f32, f32), axis: &TimeAxis, wheel_moves: bool) {
    let ctx = ui.ctx();
    let times = Rect::from_min_max(Pos2::new(left, area.top()), area.max);
    let shown = Shown {
        viewport: ctx.viewport_id(),
        layer: ui.layer_id(),
        ruler: wheel_moves.then(|| times.with_max_y(top)),
        thumb: short_thumb(times.with_min_y(area.bottom() - BAR), axis),
        times,
        tracks: area.with_min_y(top),
        sounds,
    };
    let travel = ctx.plugin_or_default::<Travel>();
    let mut travel = travel.lock();
    travel.shown = Some(shown);
    if travel.drag.is_some() {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    }
}

/// Where the thumb in `track` is held, if it is a short one, and its middle.
fn short_thumb(track: Rect, axis: &TimeAxis) -> Option<(Rect, f32)> {
    let pps = axis.view.points_per_second;
    if !(pps > 0.0 && pps.is_finite() && track.width() > HELD) {
        return None;
    }
    let start = axis.view.start.seconds();
    let end = start + f64::from(track.width()) / pps;
    let content = (axis.end.max(Tick::ZERO) + VIEW_EXTENT_PAST_END).seconds().max(end);
    if f64::from(track.width()) * (end - start) / content >= f64::from(HELD) {
        return None;
    }
    let span = ScrollSpan::new(0.0..content, start..end);
    let (at, length) = craft::behavior::scroll::thumb(&span, track.width(), SHORTEST);
    let middle = track.left() + at + length / 2.0;
    Some((Rect::from_center_size(Pos2::new(middle, track.center().y), egui::vec2(HELD, track.height())), middle))
}

impl Plugin for Travel {
    fn debug_name(&self) -> &'static str {
        "photomesa.timeline_travel"
    }

    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        let Some(shown) = self.shown.filter(|shown| shown.viewport == input.viewport_id) else { return };
        let clear = |at: Pos2| ctx.layer_id_at(at) == Some(shown.layer);
        input.events.retain_mut(|event| {
            match event {
                Event::PointerButton { pos, button: PointerButton::Middle, pressed: true, .. } if shown.takes(*pos) && clear(*pos) => {
                    self.drag = Some((shown.pane(*pos), *pos));
                    return false;
                }
                Event::PointerButton { pos, button: PointerButton::Middle, pressed: false, .. } if self.drag.is_some() => {
                    self.dragged(*pos);
                    self.drag = None;
                    return false;
                }
                Event::PointerMoved(at) => {
                    self.pointer = Some(*at);
                    self.dragged(*at);
                    at.x = self.steered(*at, &shown, clear);
                }
                Event::PointerButton { pos, button, pressed, .. } => {
                    self.pointer = Some(*pos);
                    let x = self.steered(*pos, &shown, clear);
                    if *button == PointerButton::Primary {
                        let on_thumb = shown.thumb.is_some_and(|(thumb, _)| thumb.contains(*pos)) && clear(*pos);
                        self.held = (*pressed && on_thumb).then_some(x - pos.x);
                    }
                    pos.x = x;
                }
                Event::PointerGone => (self.pointer, self.held, self.drag) = (None, None, None),
                Event::MouseWheel { delta, modifiers, .. }
                    if modifiers.is_none()
                        && delta.x == 0.0
                        && self.pointer.is_some_and(|at| shown.ruler.is_some_and(|ruler| ruler.contains(at)) && clear(at)) =>
                {
                    *delta = egui::vec2(delta.y, 0.0);
                }
                _ => {}
            }
            true
        });
    }
}

impl Shown {
    /// Whether the wheel button drags the Timeline from `at`: the times and the tracks, not the toolbar.
    fn takes(&self, at: Pos2) -> bool {
        self.times.contains(at) || self.tracks.contains(at)
    }

    fn pane(&self, at: Pos2) -> Pane {
        match at.y {
            y if y < self.tracks.top() => Pane::Neither,
            y if y < self.sounds => Pane::Videos,
            _ => Pane::Sounds,
        }
    }
}

impl Travel {
    /// Notes the running drag's step to `at`.
    fn dragged(&mut self, at: Pos2) {
        let Some((pane, last)) = &mut self.drag else { return };
        let step = at - *last;
        *last = at;
        self.moved.0 += step.x;
        match pane {
            Pane::Neither => {}
            Pane::Videos => self.moved.1 += step.y,
            Pane::Sounds => self.moved.2 += step.y,
        }
    }

    /// The x the framework gets for a pointer at `at`: over a short thumb, its middle; while
    /// it is held, as far from there as the pointer moved.
    fn steered(&self, at: Pos2, shown: &Shown, clear: impl Fn(Pos2) -> bool) -> f32 {
        match (self.held, shown.thumb) {
            (Some(by), _) => at.x + by,
            (None, Some((thumb, middle))) if thumb.contains(at) && clear(at) => middle,
            _ => at.x,
        }
    }
}
