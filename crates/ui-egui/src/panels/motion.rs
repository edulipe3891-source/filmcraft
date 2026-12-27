//! PhotoMesa: the Motion panel. A library of curves, each drawn and played as a preview, that a
//! click puts on the selected keyframes (or on every animation of the selected clips), with an
//! editor for the curve in use and controls for the route of Position and for Motion Blur.
//!
//! Everything it does is a `motion.*` or `effects.*` command. Automation ids: `motion.card.<name>`,
//! `motion.star.<name>`, `motion.graph`, `motion.handle.<out|in>` and `motion.<control>`.

use craft::host::{PickRequest, Picked};
use craft::ui::buttons::Button;
use craft::ui::choice::{Segmented, Switch};
use craft::ui::contract::{Bind, Entry, Gap, Pad, Props as _, RowAlign, Scroll, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::{Divider, Shade, Text};
use craft::ui::form::{FieldDecimals, SliderField, SliderFieldLayout};
use craft::ui::layout_components::{Row, Stack};
use craft::ui::runtime::env::Env;
use craft::ui::style::StyleCx;
use craft::ui::text::TextField;
use egui::{Align2, Color32, CornerRadius, Mesh, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use filmcraft_engine::motion::curve_of;
use filmcraft_project::motion_curve::builtin_curves;
use filmcraft_project::{CurveShape, MotionCurve};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::state::KeyframeRef;

const CARD: egui::Vec2 = vec2(84.0, 72.0);
const GRAPH_HEIGHT: f32 = 140.0;
/// Seconds one preview takes, and the part of it that moves.
const PREVIEW: (f64, f64) = (1.7, 0.75);
const MERGE: &str = "motion.panel";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Shown {
    #[default]
    All,
    Favorites,
    Mine,
}

/// What the panel remembers between frames; nothing of it is saved.
#[derive(Clone)]
struct View {
    shown: Shown,
    curve: MotionCurve,
    /// The animation the curve was read from, to read again when another is selected.
    source: Option<(KeyframeRef, MotionCurve)>,
    name: String,
    bend: f64,
}

impl Default for View {
    fn default() -> Self {
        let curve = builtin_curves().into_iter().find(|c| c.name == "Smooth").unwrap_or_else(|| MotionCurve::new("", CurveShape::Bezier([0.4, 0.0, 0.2, 1.0])));
        Self { shown: Shown::All, curve, source: None, name: String::new(), bend: 35.0 }
    }
}

/// What the panel's edits go to.
struct Target {
    /// The chosen keyframes; empty for every animation of the selected clips.
    keys: Vec<KeyframeRef>,
    first: Option<(KeyframeRef, MotionCurve)>,
    count: usize,
    /// Any clip is selected.
    selected: bool,
    /// The selected clips with an animation, and the name of the first.
    clips: usize,
    clip_name: String,
    /// An animated Position is among the selected clips.
    position: bool,
    blur: Vec<(u64, Option<usize>)>,
}

fn target(app: &FilmcraftApp) -> Target {
    let mut t = Target { keys: Vec::new(), first: None, count: 0, selected: false, clips: 0, clip_name: String::new(), position: false, blur: Vec::new() };
    let Some(seq) = app.session.active_sequence() else { return t };
    for r in &app.ui.keyframe_selection {
        let Some((_, it)) = seq.find_item(filmcraft_project::ClipId(r.clip)) else { continue };
        let Some(e) = it.effects.get(r.effect) else { continue };
        let param = match r.mask {
            Some(m) => e.masks.get(m).and_then(|m| m.param(&r.param)),
            None => e.params.get(&r.param),
        };
        let Some(k) = param.and_then(|p| p.keyframes.iter().find(|k| k.time == r.time)) else { continue };
        if !k.value.interpolates() {
            continue;
        }
        t.first.get_or_insert_with(|| (r.clone(), curve_of(k)));
        t.keys.push(r.clone());
    }
    t.count = t.keys.len();
    for clip in &app.session.state.selection {
        let Some((_, it)) = seq.find_item(*clip) else { continue };
        t.selected = true;
        let mut animated = false;
        if seq.video_tracks.iter().any(|v| v.items.iter().any(|i| i.id == *clip)) {
            t.blur.push((clip.0, it.effects.iter().position(|e| e.effect == filmcraft_render::motion_blur::ID)));
        }
        for (i, e) in it.effects.iter().enumerate() {
            if e.def().is_some_and(|d| d.kind == filmcraft_project::EffectKind::Audio) {
                continue;
            }
            for (id, p) in &e.params {
                if p.keyframes.len() < 2 || !p.value.interpolates() {
                    continue;
                }
                animated = true;
                t.position |= e.effect == "motion" && id == "position";
                if t.keys.is_empty() {
                    t.count += p.keyframes.len();
                    if t.first.is_none()
                        && let Some(k) = p.keyframes.first()
                    {
                        t.first = Some((KeyframeRef { clip: clip.0, effect: i, param: id.clone(), mask: None, time: k.time }, curve_of(k)));
                    }
                }
            }
        }
        if animated {
            t.clips += 1;
            if t.clip_name.is_empty() {
                t.clip_name = it.name.clone();
            }
        }
    }
    t
}

struct Inks {
    line: Color32,
    faint: Color32,
    text: Color32,
    muted: Color32,
    accent: Color32,
    well: Color32,
    hover: Color32,
    focus: Color32,
    font: egui::FontId,
}

fn inks(ui: &egui::Ui) -> Inks {
    let env = Env::of(ui);
    let cx = StyleCx::of_env(ui.ctx(), &env);
    let c = &cx.tokens.color;
    let ink = |v| cx.color(v).egui();
    Inks {
        line: ink(c.line.control_edge),
        faint: ink(c.line.divider),
        text: ink(c.text.normal),
        muted: ink(c.text.muted),
        accent: ink(c.accent.text),
        well: ink(c.surface.background),
        hover: ink(c.state.hover),
        focus: ink(c.line.focus),
        font: egui::TextStyle::Small.resolve(ui.style()),
    }
}

/// The lowest and highest value a curve reaches, with 0 and 1 always in.
fn span(curve: &MotionCurve) -> (f64, f64) {
    (0..=60).map(|i| curve.at(f64::from(i) / 60.0)).fold((0.0, 1.0), |(lo, hi), v| (v.min(lo), v.max(hi)))
}

fn plot(rect: Rect, (lo, hi): (f64, f64), u: f64, v: f64) -> Pos2 {
    let y = (v - lo) / (hi - lo).max(1e-6);
    pos2(rect.left() + rect.width() * u as f32, rect.bottom() - rect.height() * y as f32)
}

fn draw_curve(painter: &egui::Painter, rect: Rect, range: (f64, f64), curve: &MotionCurve, stroke: Stroke) {
    let n = (rect.width() as usize).clamp(24, 240);
    let points = (0..=n).map(|i| i as f64 / n as f64).map(|u| plot(rect, range, u, curve.at(u))).collect();
    painter.add(egui::Shape::line(points, stroke));
}

/// Where the preview's dot is at `now`: moving, then resting at the end.
fn preview_at(curve: &MotionCurve, now: f64) -> (f64, f64) {
    let u = (now.rem_euclid(PREVIEW.0) / PREVIEW.0 / PREVIEW.1).min(1.0);
    (u, curve.at(u))
}

fn star(painter: &egui::Painter, center: Pos2, r: f32, on: bool, inks: &Inks) {
    let points: Vec<Pos2> = (0..10)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / 10.0 - std::f32::consts::FRAC_PI_2;
            center + vec2(a.cos(), a.sin()) * if i % 2 == 0 { r } else { r * 0.45 }
        })
        .collect();
    if on {
        let mut mesh = Mesh::default();
        mesh.colored_vertex(center, inks.accent);
        for p in &points {
            mesh.colored_vertex(*p, inks.accent);
        }
        for i in 0..10 {
            mesh.add_triangle(0, i + 1, (i + 1) % 10 + 1);
        }
        painter.add(egui::Shape::mesh(mesh));
    } else {
        painter.add(egui::Shape::closed_line(points, Stroke::new(1.0, inks.muted)));
    }
}

/// Whether the layout only measures this run of the panel's body: nothing drawn here takes input then.
fn measuring(ui: &egui::Ui) -> bool {
    ui.is_sizing_pass() || !ui.is_visible()
}

/// Names a drawn control for screen readers and automation.
fn describe(response: &egui::Response, id: &str, label: &str, selected: bool) {
    let (enabled, label_owned) = (response.enabled(), label.to_owned());
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::Button, enabled, label_owned.clone());
        info.selected = Some(selected);
        info
    });
    response.ctx.accesskit_node_builder(response.id, |node| node.set_author_id(id.to_owned()));
}

enum Act {
    Apply(MotionCurve),
    Run(&'static str, Value),
    Import,
    Export,
}

fn card(ui: &mut egui::Ui, inks: &Inks, curve: &MotionCurve, label: &str, (picked, favorite, default): (bool, bool, bool), acts: &mut Vec<Act>) {
    let (_, rect) = ui.allocate_space(CARD);
    if measuring(ui) {
        return;
    }
    let response = ui.interact(rect, egui::Id::unique(("motion.card", &curve.name)), Sense::click());
    let star_rect = Rect::from_center_size(rect.right_top() + vec2(-11.0, 11.0), vec2(20.0, 20.0));
    let star_response = ui.interact(star_rect, response.id.with("star"), Sense::click());
    describe(&response, &format!("motion.card.{}", curve.name), label, picked);
    describe(&star_response, &format!("motion.star.{}", curve.name), &tlf!("Favorite: {name}", name = label), favorite);
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let corner = CornerRadius::same(4);
    painter.rect_filled(rect, corner, inks.well);
    let lively = response.hovered() || response.has_focus() || star_response.hovered();
    if lively {
        painter.rect_filled(rect, corner, inks.hover);
    }
    let edge = if response.has_focus() {
        Stroke::new(2.0, inks.focus)
    } else if picked {
        Stroke::new(1.5, inks.accent)
    } else {
        Stroke::new(1.0, inks.faint)
    };
    painter.rect_stroke(rect, corner, edge, StrokeKind::Inside);
    let graph = Rect::from_min_max(rect.min + vec2(9.0, 10.0), pos2(rect.right() - 22.0, rect.bottom() - 23.0));
    let range = span(curve);
    for v in [0.0, 1.0] {
        painter.line_segment([plot(graph, range, 0.0, v), plot(graph, range, 1.0, v)], Stroke::new(1.0, inks.faint));
    }
    draw_curve(&painter, graph, range, curve, Stroke::new(1.6, if picked || lively { inks.accent } else { inks.text }));
    if lively {
        // the value the animation has now, travelling beside the graph and along the curve
        let (u, v) = preview_at(curve, ui.input(|i| i.time));
        painter.circle_filled(plot(graph, range, u, v), 3.0, inks.text);
        painter.circle_filled(pos2(rect.right() - 11.0, plot(graph, range, 0.0, v).y.max(rect.top() + 24.0)), 4.0, inks.accent);
        ui.ctx().request_repaint();
    }
    star(&painter, star_rect.center(), 5.5, favorite, inks);
    let shown = if default { format!("{label} •") } else { label.to_owned() };
    let galley = painter.layout_job(egui::text::LayoutJob {
        wrap: egui::text::TextWrapping::truncate_at_width(rect.width() - 8.0),
        ..egui::text::LayoutJob::simple_singleline(shown, inks.font.clone(), inks.text)
    });
    painter.galley(pos2(rect.center().x - galley.size().x / 2.0, rect.bottom() - 4.0 - galley.size().y), galley, inks.text);
    if star_response.clicked() {
        acts.push(Act::Run("motion.favorite", json!({"name": curve.name})));
    } else if response.clicked() {
        acts.push(Act::Apply(curve.clone()));
    }
}

/// The value graph (bold) over the speed graph (filled), with the Bézier handles to drag. Returns
/// the curve a drag makes, with whether the drag starts here.
fn graph(ui: &mut egui::Ui, inks: &Inks, curve: &MotionCurve) -> Option<(MotionCurve, bool)> {
    let (_, outer) = ui.allocate_space(vec2(ui.available_width().max(120.0), GRAPH_HEIGHT));
    if measuring(ui) {
        return None;
    }
    let response = ui.interact(outer, egui::Id::unique("motion.graph"), Sense::hover());
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_role(egui::accesskit::Role::GraphicsObject);
        node.set_author_id("motion.graph".to_owned());
        node.set_label(tl!("Value and speed graph").to_owned());
        node.set_bounds(egui::accesskit::Rect { x0: outer.left().into(), y0: outer.top().into(), x1: outer.right().into(), y1: outer.bottom().into() });
    });
    let painter = ui.painter().with_clip_rect(outer.intersect(ui.clip_rect()));
    painter.rect_filled(outer, CornerRadius::same(4), inks.well);
    let handles = curve.plain_bezier();
    // the scale holds still while a handle is dragged, or it would run from the pointer
    let hold = egui::Id::unique("motion.graph.range");
    let handle = |i: usize| egui::Id::unique(("motion.handle", i));
    let dragging = ui.ctx().dragged_id().is_some_and(|id| id == handle(0) || id == handle(1));
    let mut range = span(curve);
    if let Some([_, y1, _, y2]) = handles {
        range = (range.0.min(y1).min(y2), range.1.max(y1).max(y2));
    }
    if dragging && let Some(held) = ui.data(|d| d.get_temp::<(f64, f64)>(hold)) {
        range = held;
    }
    ui.data_mut(|d| d.insert_temp(hold, range));
    let rect = outer.shrink2(vec2(16.0, 18.0));
    for i in 0..=4 {
        let x = rect.left() + rect.width() * i as f32 / 4.0;
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.0, inks.faint));
    }
    for v in [0.0, 1.0] {
        painter.line_segment([plot(rect, range, 0.0, v), plot(rect, range, 1.0, v)], Stroke::new(1.0, inks.line));
    }
    // speed: how fast the value changes, scaled to the graph's height
    let n = 120;
    let speed: Vec<f64> = (0..n).map(|i| (curve.at(f64::from(i + 1) / f64::from(n)) - curve.at(f64::from(i) / f64::from(n))).abs() * f64::from(n)).collect();
    let top = speed.iter().copied().fold(1.0, f64::max);
    let tint = inks.accent.gamma_multiply(0.22);
    let mut fill = Mesh::default();
    for (i, v) in speed.iter().enumerate() {
        let x = rect.left() + rect.width() * (i as f32 + 0.5) / n as f32;
        fill.colored_vertex(pos2(x, rect.bottom() - rect.height() * (v / top) as f32), tint);
        fill.colored_vertex(pos2(x, rect.bottom()), tint);
        if i > 0 {
            let k = i as u32 * 2;
            fill.add_triangle(k - 2, k - 1, k);
            fill.add_triangle(k - 1, k, k + 1);
        }
    }
    painter.add(egui::Shape::mesh(fill));
    draw_curve(&painter, rect, range, curve, Stroke::new(2.0, inks.text));
    painter.text(outer.left_top() + vec2(6.0, 3.0), Align2::LEFT_TOP, tl!("Value (line) and speed (area)"), inks.font.clone(), inks.muted);
    if ui.rect_contains_pointer(outer) {
        let (u, v) = preview_at(curve, ui.input(|i| i.time));
        painter.circle_filled(plot(rect, range, u, v), 4.0, inks.accent);
        ui.ctx().request_repaint();
    }
    let mut changed = None;
    if let Some(points) = handles {
        for (i, (end, key, label)) in [((0.0, 0.0), "out", tl!("Leaving handle")), ((1.0, 1.0), "in", tl!("Arriving handle"))].into_iter().enumerate() {
            let at = plot(rect, range, points[i * 2], points[i * 2 + 1]);
            let hit = ui.interact(Rect::from_center_size(at, vec2(18.0, 18.0)), handle(i), Sense::drag());
            describe(&hit, &format!("motion.handle.{key}"), label, false);
            painter.line_segment([plot(rect, range, end.0, end.1), at], Stroke::new(1.0, inks.accent));
            painter.circle_filled(at, if hit.hovered() || hit.dragged() { 6.0 } else { 4.5 }, inks.accent);
            if hit.has_focus() {
                painter.circle_stroke(at, 8.0, Stroke::new(2.0, inks.focus));
            }
            if (hit.dragged() || hit.drag_started())
                && let Some(p) = hit.interact_pointer_pos()
            {
                let mut next = points;
                next[i * 2] = f64::from((p.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
                next[i * 2 + 1] = (range.0 + f64::from((rect.bottom() - p.y) / rect.height()) * (range.1 - range.0)).clamp(-1.5, 2.5);
                if next != points || hit.drag_started() {
                    changed = Some((MotionCurve::new("", CurveShape::Bezier(next)), hit.drag_started()));
                }
            }
        }
    }
    changed
}

fn library(ui: &mut egui::Ui, inks: &Inks, app: &FilmcraftApp, view: &View, acts: &mut Vec<Act>) {
    let lib = &app.session.motion;
    let stock = builtin_curves();
    let rows: Vec<(&MotionCurve, bool)> = stock.iter().map(|c| (c, true)).chain(lib.user.iter().map(|c| (c, false))).collect();
    let rows: Vec<_> = rows
        .into_iter()
        .filter(|(c, stock)| match view.shown {
            Shown::All => true,
            Shown::Favorites => lib.favorites.contains(&c.name),
            Shown::Mine => !stock,
        })
        .collect();
    if rows.is_empty() {
        let hint = if view.shown == Shown::Mine { tl!("Curves you save appear here.") } else { tl!("Click the star of a curve to keep it here.") };
        Text::new(hint).shade(Shade::Faint).show(ui);
        return;
    }
    let gap = 6.0;
    let across = (((ui.available_width() + gap) / (CARD.x + gap)) as usize).max(1);
    for line in rows.chunks(across) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (curve, stock) in line {
                let label = if *stock { crate::i18n::t(&curve.name).to_string() } else { curve.name.clone() };
                let marks = (view.curve.name == curve.name, lib.favorites.contains(&curve.name), lib.default_curve.as_deref() == Some(curve.name.as_str()));
                card(ui, inks, curve, &label, marks, acts);
            }
        });
    }
}

/// One slider that edits the curve as it moves.
fn slider(
    ui: &mut egui::Ui,
    key: &str,
    label: &str,
    value: f64,
    range: std::ops::RangeInclusive<f64>,
    unit: &'static str,
) -> Vec<craft::behavior::EditEvent<f64>> {
    SliderField::new(label.to_owned(), Bind::given(value), range)
        .step(1.0)
        .unit(unit)
        .layout(SliderFieldLayout::Stacked)
        .field_decimals(FieldDecimals::Step)
        .field_sizing(Sizing::Content)
        .automation_key(format!("motion.{key}"))
        .show(ui)
        .edit
        .events
        .into_iter()
        .collect()
}

fn button(ui: &mut egui::Ui, key: &str, label: &str, enabled: bool) -> bool {
    Button::new(label.to_owned()).enabled(enabled).automation_key(format!("motion.{key}")).show(ui).clicked()
}

/// Shows the Motion panel.
pub(crate) fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    let state = egui::Id::unique("photomesa.motion.view");
    // scrolling and the filter put other cards where one was
    ui.ctx().allow_widget_id_changes_in(ui.max_rect().expand(40.0));
    let mut view: View = ui.data(|d| d.get_temp(state)).unwrap_or_default();
    let target = target(app);
    // another animation selected (or its curve changed elsewhere, as by Undo): the editor follows it
    if target.first != view.source {
        if let Some((_, curve)) = &target.first {
            view.curve = curve.clone();
        }
        view.source = target.first.clone();
    }
    let inks = inks(ui);
    let mut acts = Vec::new();
    // edits of the curve in hand, each a step of its own or part of a drag
    let mut edits: Vec<(craft::behavior::EditEvent<f64>, MotionCurve, &'static str)> = Vec::new();
    let mut dragged = None;
    let mut bends = Vec::new();
    Stack::new().fill().pad(Pad::Regular).gap(Gap::Item).scroll(Scroll::vertical()).show(ui, |ui, _| {
        let heading = match (target.keys.len(), target.count, target.clips) {
            (0, 0, _) if !target.selected => tl!("Select a clip with an animation, or keyframes in Effect Controls.").to_owned(),
            (0, 0, _) => tl!("This clip has no animation yet: a property needs two keyframes in Effect Controls.").to_owned(),
            (0, n, 1) => tlf!("Applies to every animation of “{clip}” ({n} keyframes)", clip = target.clip_name, n = n),
            (0, n, clips) => tlf!("Applies to every animation of {clips} clips ({n} keyframes)", clips = clips, n = n),
            (n, ..) => tlf!("Applies to {n} selected keyframe(s)", n = n),
        };
        Text::new(heading).shade(Shade::Muted).automation_key("motion.target").show(ui);
        dragged = graph(ui, &inks, &view.curve);
        for e in slider(ui, "intensity", tl!("Intensity"), view.curve.intensity * 100.0, 0.0..=MotionCurve::MAX_INTENSITY * 100.0, "%") {
            let v = e.value().copied().unwrap_or(view.curve.intensity * 100.0);
            edits.push((e, MotionCurve { intensity: v / 100.0, ..view.curve.clone() }, "intensity"));
        }
        let entries = [Entry::new(0u8, tl!("All").to_owned()), Entry::new(1u8, tl!("Favorites").to_owned()), Entry::new(2u8, tl!("My Curves").to_owned())];
        let out = Segmented::new(tl!("Curves"), Bind::given(view.shown as u8), &entries).automation_key("motion.shown").show(ui);
        if let Some(v) = out.events.landed() {
            view.shown = [Shown::All, Shown::Favorites, Shown::Mine][usize::from(*v).min(2)];
        }
        library(ui, &inks, app, &view, &mut acts);
        Divider::horizontal().show(ui);

        match view.curve.shape {
            CurveShape::Bezier(_) => {
                if let Some([x1, y1, x2, y2]) = view.curve.plain_bezier() {
                    // the numbers of the handles: how long each end eases, and how far the value leans there
                    type Put = fn([f64; 4], f64) -> [f64; 4];
                    let rows: [(&'static str, &str, f64, std::ops::RangeInclusive<f64>, Put); 4] = [
                        ("outInfluence", tl!("Leaving influence"), x1 * 100.0, 0.0..=100.0, |[_, b, c, d], v| [v, b, c, d]),
                        ("outValue", tl!("Leaving value"), y1 * 100.0, -150.0..=250.0, |[a, _, c, d], v| [a, v, c, d]),
                        ("inInfluence", tl!("Arriving influence"), (1.0 - x2) * 100.0, 0.0..=100.0, |[a, b, _, d], v| [a, b, 1.0 - v, d]),
                        ("inValue", tl!("Arriving value"), y2 * 100.0, -150.0..=250.0, |[a, b, c, _], v| [a, b, c, v]),
                    ];
                    for (key, label, value, range, put) in rows {
                        for e in slider(ui, key, label, value, range, "%") {
                            let v = e.value().copied().unwrap_or(value) / 100.0;
                            edits.push((e, MotionCurve::new("", CurveShape::Bezier(put([x1, y1, x2, y2], v))), key));
                        }
                    }
                } else {
                    Text::new(tl!("Turn Mirror off to move the handles.")).shade(Shade::Faint).show(ui);
                }
            }
            CurveShape::Bounce { bounces } => {
                for e in slider(ui, "bounces", tl!("Bounces"), f64::from(bounces), 1.0..=8.0, "") {
                    let n = e.value().copied().unwrap_or(f64::from(bounces)).round() as u32;
                    edits.push((e, MotionCurve { shape: CurveShape::Bounce { bounces: n }, ..view.curve.clone() }, "bounces"));
                }
            }
            CurveShape::Elastic { cycles } => {
                for e in slider(ui, "cycles", tl!("Swings"), cycles, 1.0..=12.0, "") {
                    let v = e.value().copied().unwrap_or(cycles);
                    edits.push((e, MotionCurve { shape: CurveShape::Elastic { cycles: v }, ..view.curve.clone() }, "cycles"));
                }
            }
            CurveShape::Spring { cycles, damping } => {
                for e in slider(ui, "cycles", tl!("Swings"), cycles, 1.0..=12.0, "") {
                    let v = e.value().copied().unwrap_or(cycles);
                    edits.push((e, MotionCurve { shape: CurveShape::Spring { cycles: v, damping }, ..view.curve.clone() }, "cycles"));
                }
                for e in slider(ui, "damping", tl!("Damping"), damping, 1.0..=20.0, "") {
                    let v = e.value().copied().unwrap_or(damping);
                    edits.push((e, MotionCurve { shape: CurveShape::Spring { cycles, damping: v }, ..view.curve.clone() }, "damping"));
                }
            }
        }
        Row::new().wrap(true).align(RowAlign::Center).show(ui, |ui, _| {
            for (key, label, on) in [("reverse", tl!("Reverse"), view.curve.reversed), ("mirror", tl!("Mirror"), view.curve.mirrored)] {
                let out = Switch::new(Bind::given(on)).label(label.to_owned()).automation_key(format!("motion.{key}")).show(ui);
                if let Some(v) = out.events.landed() {
                    let mut c = view.curve.clone();
                    if key == "reverse" {
                        c.reversed = *v
                    } else {
                        c.mirrored = *v
                    }
                    acts.push(Act::Apply(c));
                }
            }
        });
        let ready = target.count > 0;
        Row::new().wrap(true).show(ui, |ui, _| {
            if button(ui, "smoothOut", tl!("Auto Smooth"), true)
                && let Some(c) = app.session.motion.find("Smooth")
            {
                acts.push(Act::Apply(c));
            }
            if button(ui, "apply", tl!("Apply"), ready) {
                acts.push(Act::Apply(view.curve.clone()));
            }
            if button(ui, "copy", tl!("Copy Curve"), ready)
                && let Some((key, _)) = &target.first
            {
                acts.push(Act::Run("motion.copyCurve", json!({"keyframes": [key]})));
            }
            if button(ui, "paste", tl!("Paste Curve"), ready && app.session.motion.copied.is_some()) {
                let p = if target.keys.is_empty() { json!({}) } else { json!({"keyframes": target.keys}) };
                acts.push(Act::Run("motion.pasteCurve", p));
            }
        });
        Divider::horizontal().show(ui);

        // the library: save the curve in hand, and what new keyframes take
        TextField::new(tl!("Curve name"), Bind::bound(&mut view.name)).placeholder(tl!("Name for this curve")).automation_key("motion.name").show(ui);
        let mine = app.session.motion.user.iter().any(|c| c.name == view.curve.name);
        Row::new().wrap(true).show(ui, |ui, _| {
            if button(ui, "save", tl!("Save Curve"), !view.name.trim().is_empty()) {
                acts.push(Act::Run("motion.saveCurve", json!({"name": view.name.trim(), "curve": view.curve})));
            }
            if button(ui, "delete", tl!("Delete Curve"), mine) {
                acts.push(Act::Run("motion.deleteCurve", json!({"name": view.curve.name})));
            }
            if button(ui, "import", tl!("Import Curves…"), true) {
                acts.push(Act::Import);
            }
            if button(ui, "export", tl!("Export Curves…"), !app.session.motion.user.is_empty()) {
                acts.push(Act::Export);
            }
            let named = app.session.motion.find(&view.curve.name).is_some();
            if button(ui, "setDefault", tl!("Use for New Keyframes"), named) {
                acts.push(Act::Run("motion.setDefault", json!({"name": view.curve.name})));
            }
        });
        Divider::horizontal().show(ui);

        Text::new(tl!("Path between positions")).show(ui);
        Row::new().wrap(true).show(ui, |ui, _| {
            for (key, label) in [("straight", tl!("Straight")), ("smooth", tl!("Smooth Path")), ("arc", tl!("Arc"))] {
                if button(ui, &format!("path.{key}"), label, target.position) {
                    let mut p = json!({"mode": key});
                    if key == "arc" {
                        p["bend"] = json!(view.bend / 100.0);
                    }
                    acts.push(Act::Run("motion.setPath", p));
                }
            }
        });
        if target.position {
            bends = slider(ui, "bend", tl!("Arc bend"), view.bend, -100.0..=100.0, "%");
        }
        let blurred = !target.blur.is_empty() && target.blur.iter().all(|(_, at)| at.is_some());
        let out =
            Switch::new(Bind::given(blurred)).label(tl!("Motion Blur").to_owned()).enabled(!target.blur.is_empty()).automation_key("motion.blur").show(ui);
        if let Some(on) = out.events.landed() {
            for (clip, at) in &target.blur {
                match (on, at) {
                    (true, None) => acts.push(Act::Run("effects.apply", json!({"clips": [clip], "effect": "motion_blur"}))),
                    (false, Some(i)) => acts.push(Act::Run("effects.remove", json!({"clip": clip, "index": i}))),
                    _ => {}
                }
            }
        }
        if blurred {
            Text::new(tl!("Amount, shutter angle and samples are in Effect Controls.")).shade(Shade::Faint).show(ui);
        }
    });

    let params = |curve: &MotionCurve| {
        let mut p = json!({"curve": curve});
        if !target.keys.is_empty() {
            p["keyframes"] = json!(target.keys);
        }
        p
    };
    let mut failed = None;
    for (event, curve, _) in edits {
        let curve = curve.sane();
        if target.count > 0 {
            if let Err(e) = crate::value_edit::run(app, &event, "motion.apply", params(&curve), MERGE) {
                failed = Some(e);
            }
            // the editor reads it back from the keyframes, a cancelled drag included
        } else if event.value().is_some() {
            view.curve = curve;
        }
    }
    if let Some((curve, begin)) = dragged {
        let curve = curve.sane();
        if target.count > 0 {
            let mut p = params(&curve);
            p["merge"] = json!(MERGE);
            p["begin"] = json!(begin);
            failed = app.session.execute("motion.apply", p).err().map(|e| e.to_string()).or(failed);
        }
        view.curve = curve;
    }
    for event in bends {
        if let Some(v) = event.value() {
            view.bend = *v;
        }
        let p = json!({"mode": "arc", "bend": view.bend / 100.0});
        if let Err(e) = crate::value_edit::run(app, &event, "motion.setPath", p, "motion.panel.bend") {
            failed = Some(e);
        }
    }
    for act in acts {
        let result = match act {
            Act::Apply(curve) => {
                view.curve = curve.clone();
                if target.count > 0 { app.session.execute("motion.apply", params(&curve)).map(|_| ()) } else { Ok(()) }
            }
            Act::Run(cmd, p) => {
                let done = app.session.execute(cmd, p);
                if cmd == "motion.saveCurve" && done.is_ok() {
                    view.curve.name = std::mem::take(&mut view.name).trim().to_owned();
                    view.shown = Shown::Mine;
                }
                done.map(|_| ())
            }
            Act::Import => {
                let request = PickRequest::open("motionCurves").filter(tl!("Motion curves"), &["json"]);
                app.pick_ui(request, |app, picked| {
                    let Picked::Paths(paths) = picked else { return };
                    for path in paths {
                        app.ui.status = match app.session.execute("motion.importCurves", json!({"path": path.to_string_lossy()})) {
                            Ok(v) => tlf!("Imported {n} curve(s)", n = v["imported"].as_array().map_or(0, Vec::len)),
                            Err(e) => e.to_string(),
                        };
                    }
                });
                Ok(())
            }
            Act::Export => {
                let request = PickRequest::save("motionCurves").filter(tl!("Motion curves"), &["json"]).file_name("PhotoMesa curves.json".to_owned());
                app.pick_ui(request, |app, picked| {
                    let Picked::Saved { path, .. } = picked else { return };
                    app.ui.status = match app.session.execute("motion.exportCurves", json!({"path": path.to_string_lossy()})) {
                        Ok(v) => tlf!("Exported {n} curve(s)", n = v["exported"].as_u64().unwrap_or(0)),
                        Err(e) => e.to_string(),
                    };
                });
                Ok(())
            }
        };
        failed = result.err().map(|e| e.to_string()).or(failed);
    }
    if let Some(e) = failed {
        app.ui.status = e;
    }
    ui.data_mut(|d| d.insert_temp(state, view));
}
