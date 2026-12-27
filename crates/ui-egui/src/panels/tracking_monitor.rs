//! PhotoMesa: the tracker on the Program picture, while the Motion Tracking panel is open. The
//! region is drawn where it was measured, with the route around the playhead; dragging it moves it
//! (a correction, once it was tracked), its corners change its size, and with New Tracker armed a
//! drag anywhere draws a region.

use craft::behavior::kurbo::Point;
use craft::behavior::{CancelReason, CanvasView, Cursor, CursorIcon};
use craft::theme::variant::Tone;
use craft::ui::canvas::{CanvasTool, ToolAction, ToolContext, ToolPass, ToolPath, ToolPointer};
use craft::ui::primitives::{ContentPainterCx, Draw, StrokeWidth};
use egui::{Pos2, Rect, Stroke, StrokeKind, vec2};
use filmcraft_engine::tracking::{TrackerSel, clip_matrix, place};
use filmcraft_geom::{Affine, Vec2};
use filmcraft_project::{TrackSample, Tracker};
use serde_json::{Value, json};

use crate::FilmcraftApp;

/// Frames of the route drawn on each side of the playhead.
const ROUTE: usize = 150;
/// How near a corner or the region a press takes it, in screen points.
const REACH: f32 = 9.0;
/// Measurements less sure than this are drawn as doubtful.
pub(crate) const DOUBTFUL: f64 = 0.5;

/// What the pointer is doing to the region.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    Move,
    Corner,
    New,
}

#[derive(Clone, Copy, Debug)]
struct Press {
    grab: Grab,
    from: Point,
    to: Point,
    moved: bool,
}

/// The tracker as the monitor shows it this frame.
#[derive(Clone)]
pub(crate) struct Scene {
    /// From sequence pixels to the canvas's units, in which a new region is drawn: the video it goes on
    /// is the one under it.
    canvas: Affine,
    /// From the tracked clip's pixels to the canvas's units.
    place: Affine,
    region: Option<Region>,
}

#[derive(Clone)]
struct Region {
    sel: TrackerSel,
    at: TrackSample,
    size: Vec2,
    ellipse: bool,
    measured: bool,
    route: Vec<(Vec2, f64)>,
}

/// The tool that edits the region (`app.tracking.tool`).
#[derive(Clone, Default)]
pub(crate) struct RegionTool {
    /// A drag draws a new region.
    pub(crate) drawing: bool,
    scene: Option<Scene>,
    press: Option<Press>,
    run: Vec<(&'static str, Value)>,
}

fn doc(p: Vec2) -> Point {
    Point::new(p.x, p.y)
}

fn vec(p: Point) -> Vec2 {
    Vec2::new(p.x, p.y)
}

/// The measurements around `t`, evened out as they will be used.
fn route(tracker: &Tracker, t: filmcraft_time::Tick) -> Vec<(Vec2, f64)> {
    let i = tracker.samples.partition_point(|s| s.time < t);
    // a margin, so the ends of the window do not bend the averages
    let (from, to) = (i.saturating_sub(ROUTE + 24), (i + ROUTE + 24).min(tracker.samples.len()));
    let part = Tracker {
        samples: tracker.samples.get(from..to).unwrap_or_default().to_vec(),
        name: String::new(),
        id: 0,
        center: tracker.center,
        size: tracker.size,
        ellipse: tracker.ellipse,
        method: tracker.method,
        smoothing: tracker.smoothing,
    };
    part.smoothed().samples.iter().map(|s| (s.center, s.confidence)).collect()
}

/// Reads the tracker for this frame; `None` while the panel is closed or the playhead is elsewhere.
pub(crate) fn scene(app: &mut FilmcraftApp, ctx: &egui::Context) -> Option<Scene> {
    app.tracking.tool.scene = None;
    if ctx.cumulative_frame_nr().saturating_sub(app.tracking.seen?) > 1 {
        app.tracking.tool.drawing = false;
        app.tracking.tool.press = None;
        return None;
    }
    let ph = app.session.playhead();
    let seq = app.session.active_sequence()?;
    let par = super::monitor_view::pixel_aspect(app, super::monitor::Which::Program);
    let par = if par.is_finite() && par > 0.0 { par } else { 1.0 };
    let canvas = Affine::scale(par, 1.0);
    let found = app.session.state.selected_tracker.and_then(|sel| {
        let (_, it) = seq.find_item(sel.clip).filter(|(_, it)| ph >= it.start && ph < it.end())?;
        let place_of = canvas.then_apply(&clip_matrix(&app.session, sel.clip, ph)?);
        let tracker = it.trackers.iter().find(|t| t.id == sel.tracker)?;
        let at = place(&app.session, sel, ph)?;
        let measured = !tracker.samples.is_empty();
        Some((place_of, Region { sel, at, size: tracker.size, ellipse: tracker.ellipse, measured, route: route(tracker, at.time) }))
    });
    let (place, region) = found.map_or((canvas, None), |(p, r)| (p, Some(r)));
    let scene = Scene { canvas, place, region };
    app.tracking.tool.scene = Some(scene.clone());
    Some(scene)
}

impl Region {
    /// The corners in the canvas's units, `at` and `size` given for a drag in progress.
    fn corners(place: &Affine, at: &TrackSample, size: Vec2) -> [Point; 4] {
        let m = place.then_apply(&at.matrix());
        [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].map(|(x, y)| doc(m.apply(Vec2::new(size.x * x, size.y * y))))
    }
}

fn inside(poly: &[Pos2], p: Pos2) -> bool {
    let mut odd = false;
    for (i, a) in poly.iter().enumerate() {
        let b = poly[(i + 1) % poly.len()];
        if (a.y <= p.y) != (b.y <= p.y) && a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) > p.x {
            odd = !odd;
        }
    }
    odd
}

impl RegionTool {
    /// What a press at `p` would take.
    fn grab_at(&self, view: &CanvasView, p: Pos2) -> Option<Grab> {
        let scene = self.scene.as_ref()?;
        if self.drawing {
            return Some(Grab::New);
        }
        let r = scene.region.as_ref()?;
        let corners = Region::corners(&scene.place, &r.at, r.size).map(|c| view.to_screen(c));
        if corners.iter().any(|c| c.distance(p) <= REACH) {
            return Some(Grab::Corner);
        }
        let middle = view.to_screen(doc(scene.place.apply(r.at.center)));
        (inside(&corners, p) || middle.distance(p) <= REACH).then_some(Grab::Move)
    }

    /// The region as the drag in progress leaves it: its place and size.
    fn dragged(&self) -> Option<(Vec2, Vec2)> {
        let (scene, press) = (self.scene.as_ref()?, self.press.filter(|p| p.moved)?);
        let back = if press.grab == Grab::New { scene.canvas } else { scene.place }.inverse()?;
        let (from, to) = (back.apply(vec(press.from)), back.apply(vec(press.to)));
        if press.grab == Grab::New {
            let d = to - from;
            return Some(((from + to) * 0.5, Vec2::new(d.x.abs().max(4.0), d.y.abs().max(4.0))));
        }
        let r = scene.region.as_ref()?;
        if press.grab == Grab::Move {
            return Some((r.at.center + (to - from), r.size));
        }
        let local = r.at.matrix().inverse()?;
        // the corner taken keeps its distance to the pointer
        let (a, b) = (local.apply(from), local.apply(to));
        let grow = |half: f64, a: f64, b: f64| ((half + (b - a) * a.signum()) * 2.0).max(8.0);
        Some((r.at.center, Vec2::new(grow(r.size.x / 2.0, a.x, b.x), grow(r.size.y / 2.0, a.y, b.y))))
    }
}

/// The tool, when the pointer is on the region, is dragging it or is to draw a new one; otherwise
/// the monitor's own tools keep the picture.
pub(crate) fn tool<'a>(app: &'a mut FilmcraftApp, ui: &egui::Ui, pass: &ToolPass) -> Option<&'a mut RegionTool> {
    let tool = &mut app.tracking.tool;
    let view = pass.space.as_ref()?.view;
    let over = ui.input(|i| i.pointer.interact_pos().or(i.pointer.latest_pos())).filter(|p| pass.rect.contains(*p));
    let wanted = tool.press.is_some() || over.is_some_and(|p| tool.grab_at(&view, p).is_some());
    wanted.then_some(tool)
}

/// Runs what the tool asked for.
pub(crate) fn finish(app: &mut FilmcraftApp) {
    for (command, params) in std::mem::take(&mut app.tracking.tool.run) {
        let done = app.session.execute(command, params);
        super::tracking::say(app, done.err().map(|e| e.to_string()));
    }
}

impl CanvasTool for RegionTool {
    fn press(&mut self, pointer: &ToolPointer, cx: &mut ToolContext<'_>) -> ToolAction {
        let Some(view) = cx.space().map(|s| s.view) else { return ToolAction::Ignored };
        let Some(grab) = self.grab_at(&view, pointer.pos) else { return ToolAction::Ignored };
        let at = view.to_doc(pointer.pos);
        self.press = Some(Press { grab, from: at, to: at, moved: false });
        ToolAction::Claimed
    }

    fn drag(&mut self, pointer: &ToolPointer, cx: &mut ToolContext<'_>) {
        let Some(view) = cx.space().map(|s| s.view) else { return };
        if let Some(press) = &mut self.press {
            press.to = view.to_doc(pointer.pos);
            press.moved = true;
        }
    }

    fn release(&mut self, _: &ToolPointer, _: &mut ToolContext<'_>) {
        let dragged = self.dragged();
        let (Some(press), Some(scene)) = (self.press.take(), self.scene.as_ref()) else { return };
        if press.grab == Grab::New {
            self.drawing = false;
            // a click, or a drag too small to mean a size, puts one of the usual size there
            let small = dragged.is_none_or(|(_, size)| size.x < 12.0 || size.y < 12.0);
            let Some(back) = scene.canvas.inverse() else { return };
            let c = if small { back.apply(vec(press.from)) } else { dragged.map_or(Vec2::ZERO, |d| d.0) };
            let mut p = json!({"space": "sequence", "center": [c.x, c.y]});
            if let Some((_, size)) = dragged.filter(|_| !small) {
                p["size"] = json!([size.x, size.y]);
            }
            self.run.push(("tracking.add", p));
            return;
        }
        let (Some((center, size)), Some(r)) = (dragged, scene.region.as_ref()) else { return };
        let mut p = json!({"clip": r.sel.clip.0, "tracker": r.sel.tracker});
        if press.grab == Grab::Corner {
            p["size"] = json!([size.x, size.y]);
            self.run.push(("tracking.set", p));
        } else {
            p["center"] = json!([center.x, center.y]);
            self.run.push((if r.measured { "tracking.correct" } else { "tracking.set" }, p));
        }
    }

    fn cancel(&mut self, _: CancelReason, _: &mut ToolContext<'_>) {
        self.press = None;
    }

    /// The region is painted with the picture ([`paint`]), whether or not this tool has the pointer.
    fn paint(&self, _: &Draw<'_>, _: &ToolContext<'_>) {}

    fn cursor(&self, cx: &ToolContext<'_>) -> Cursor {
        let grab = self.press.map(|p| p.grab).or_else(|| self.grab_at(&cx.space()?.view, cx.pointer.as_ref()?.pos));
        Cursor::System(match grab {
            Some(Grab::Move) => CursorIcon::Move,
            Some(Grab::Corner | Grab::New) => CursorIcon::Crosshair,
            None => CursorIcon::Default,
        })
    }

    fn command_form(&self) -> ToolPath {
        ToolPath::Command("tracking.set")
    }
}

/// Paints the route and the region over the picture. Returns the region's screen rectangle.
pub(crate) fn paint(scene: &Scene, tool: &RegionTool, cx: &ContentPainterCx<'_>, view: &CanvasView) -> Option<Rect> {
    let style = cx.style_cx();
    let overlay = &style.tokens.color.overlay;
    let (line, fill, halo) = (style.color(overlay.line).egui(), style.color(overlay.handle_fill).egui(), style.color(overlay.halo).egui());
    let doubt = style.tone(Tone::Bad).egui();
    let screen = |p: Vec2| view.to_screen(doc(scene.place.apply(p)));
    let width = cx.stroke_width(StrokeWidth::Medium);
    let new = tool.press.is_some_and(|p| p.grab == Grab::New);
    let place = if new { &scene.canvas } else { &scene.place };
    let mut out = None;
    if let Some(r) = scene.region.as_ref().filter(|_| !new) {
        for pair in r.route.windows(2) {
            let ends = [screen(pair[0].0), screen(pair[1].0)];
            if ends.iter().all(|p| p.is_finite()) {
                cx.painter.line_segment(ends, Stroke::new(width, if pair[1].1 < DOUBTFUL { doubt } else { line }));
            }
        }
    }
    let drawn = match (tool.dragged(), &scene.region) {
        (Some((center, size)), r) => {
            let still = TrackSample { time: filmcraft_time::Tick::ZERO, center, scale: 1.0, rotation: 0.0, confidence: 1.0, manual: true };
            let at = r.as_ref().filter(|_| !new).map_or(still, |r| TrackSample { center, confidence: 1.0, ..r.at });
            Some((at, size, r.as_ref().is_some_and(|r| r.ellipse && !new)))
        }
        (None, Some(r)) if !new => Some((r.at, r.size, r.ellipse)),
        _ => None,
    };
    if let Some((at, size, ellipse)) = drawn {
        let corners = Region::corners(place, &at, size).map(|c| view.to_screen(c));
        if !corners.iter().all(|c| c.is_finite()) {
            return None;
        }
        let ink = if at.confidence < DOUBTFUL { doubt } else { line };
        let m = place.then_apply(&at.matrix());
        let outline: Vec<Pos2> = if ellipse {
            (0..48)
                .map(|i| f64::from(i) / 48.0 * std::f64::consts::TAU)
                .map(|a| view.to_screen(doc(m.apply(Vec2::new(size.x / 2.0 * a.cos(), size.y / 2.0 * a.sin())))))
                .collect()
        } else {
            corners.to_vec()
        };
        cx.painter.add(egui::Shape::closed_line(outline.clone(), Stroke::new(width + 2.0, halo)));
        cx.painter.add(egui::Shape::closed_line(outline, Stroke::new(width, ink)));
        let side = style.tokens.size.handle.sm;
        for c in corners {
            let square = Rect::from_center_size(c, vec2(side, side));
            cx.painter.rect_filled(square, 0.0, fill);
            cx.painter.rect_stroke(square, 0.0, Stroke::new(width, ink), StrokeKind::Middle);
        }
        let middle = view.to_screen(doc(m.apply(Vec2::ZERO)));
        for by in [vec2(5.0, 0.0), vec2(0.0, 5.0)] {
            cx.painter.line_segment([middle - by, middle + by], Stroke::new(width, ink));
        }
        out = Some(Rect::from_points(&corners));
    }
    out
}
