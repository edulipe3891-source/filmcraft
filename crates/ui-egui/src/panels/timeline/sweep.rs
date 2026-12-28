//! The box selection reaches the tracks scrolled out of sight. The framework sweeps only the rows it shows, so a box
//! from the video tracks down to the last sound missed the sounds in between and below, and an edit of that selection
//! left them behind. A hidden track counts as swept when it lies between two swept ones, or past the edge the box
//! crosses.

use craft::behavior::SelectionChange;
use craft::timeline::ui::TimelineEdit;
use craft::timeline::ui::panel::TimelineRow;
use filmcraft_project::{Sequence, Track};
use filmcraft_time::{Tick, TimeRange};

use crate::FilmcraftApp;
use crate::state::Tool;

/// Where the running box began: the time, which stays while the view scrolls, and the screen y.
#[derive(Clone, Copy)]
pub struct Began {
    at: Tick,
    y: f32,
    /// Escape ended it: the rest of the press sweeps nothing.
    ended: bool,
}

/// Adds the clips of the hidden tracks the running box sweeps to the selection it reports.
pub(super) fn reach_hidden(app: &mut FilmcraftApp, ctx: &egui::Context, edits: &mut [TimelineEdit]) {
    let escape = crate::framework::escape_arrived(ctx) || crate::framework::escape_pressed(ctx);
    let (down, released, dragging, origin, at, mods) = ctx.input(|i| {
        let p = &i.pointer;
        (p.primary_down(), p.primary_released(), p.is_decidedly_dragging(), p.press_origin(), p.latest_pos(), i.modifiers)
    });
    let (Some(axis), Some(left)) = (&app.tl.axis, app.tl.rows.first().map(|row| row.lane_left)) else { return };
    if down && dragging && app.tl.sweep.is_none() {
        app.tl.sweep = origin.map(|origin| Began { at: axis.view.time_at(origin.x, left), y: origin.y, ended: false });
    }
    if !(down || released) || app.ui.tool != Tool::Selection {
        app.tl.sweep = None;
    }
    if let Some(sweep) = &mut app.tl.sweep {
        sweep.ended |= escape;
    }
    let (Some(began), Some(at)) = (app.tl.sweep, at) else { return };
    if released {
        app.tl.sweep = None;
    }
    // A Cmd/Ctrl box toggles what it sweeps, which the framework works out from the clips it shows.
    if began.ended || mods.command || mods.ctrl {
        return;
    }
    let Some(seq) = app.session.active_sequence() else { return };
    let to = axis.view.time_at(at.x, left);
    let within = TimeRange::from_bounds(began.at.min(to), began.at.max(to));
    let hidden: Vec<_> = hidden_swept(seq, &app.tl.rows, (began.y.min(at.y), began.y.max(at.y)))
        .into_iter()
        .flat_map(|track| &track.items)
        .filter(|item| item.range().overlaps(&within))
        .map(|item| craft::timeline::ClipId(item.id.0))
        .collect();
    if hidden.is_empty() {
        return;
    }
    for edit in edits {
        let TimelineEdit::Select { change, .. } = edit else { continue };
        match change {
            SelectionChange::Set(ids) => {
                let more: Vec<_> = hidden.iter().filter(|id| !ids.contains(id)).copied().collect();
                ids.extend(more);
            }
            SelectionChange::Clear => *change = SelectionChange::Set(hidden.clone()),
            _ => {}
        }
    }
}

/// The unlocked tracks out of sight that a box from `top` to `bottom` on the screen sweeps.
fn hidden_swept<'s>(seq: &'s Sequence, rows: &[TimelineRow], (top, bottom): (f32, f32)) -> Vec<&'s Track> {
    // As they lie on the screen, top to bottom.
    let tracks: Vec<&Track> = seq.video_tracks.iter().rev().chain(&seq.audio_tracks).collect();
    let videos = seq.video_tracks.len();
    let seen: Vec<Option<egui::Rangef>> =
        tracks.iter().map(|track| rows.iter().find(|row| row.track.0 == track.id.0 && row.visible.height() >= 1.0).map(|row| row.visible.y_range())).collect();
    let swept = |side: std::ops::Range<usize>| {
        let shown: Vec<usize> = side.clone().filter(|&at| seen[at].is_some()).collect();
        let y = |at: usize| seen[at].unwrap_or(egui::Rangef::NOTHING);
        let touched: Vec<usize> = shown.iter().copied().filter(|&at| y(at).min < bottom && y(at).max > top).collect();
        let (first, last) = (*touched.first()?, *touched.last()?);
        // Past the edge of the side's first or last row in sight, the box goes on over the ones scrolled out there.
        let from = if Some(&first) == shown.first() && top < y(first).min { side.start } else { first };
        let to = if Some(&last) == shown.last() && bottom > y(last).max { side.end - 1 } else { last };
        Some(from..=to)
    };
    [swept(0..videos), swept(videos..tracks.len())]
        .into_iter()
        .flatten()
        .flatten()
        .filter(|&at| seen[at].is_none() && !tracks[at].locked)
        .map(|at| tracks[at])
        .collect()
}
