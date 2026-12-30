//! Import page: the media sources of the open project. Starting or opening a project is the Home page's
//! (`panels::home`).

use craft::behavior::{IconId, keyed};
use craft::ui::contract::{ActivateOn, Bind, CollectionEvent, Gap, Props as _, Show as _, ShowCollection as _, ShowContainer as _};
use craft::ui::display::{Shade, Text};
use craft::ui::layout_components::Stack;
use craft::ui::list::ThumbSize;
use craft::ui::primitives::IconSpec;
use craft::ui::shell::{RecentRows, RecentSort, RecentView, StartLayout, StartPlace, StartScreen};
use craft::ui::style::TypeRole;
use craft::ui::tile_grid::{CardText, GridZoom, Tile, TileGrid};
use serde_json::json;

use crate::FilmcraftApp;

/// Source cards leave room for a translated description below the icon.
const SOURCE_CARD_GLYPHS: f32 = 5.5;

/// Picture height in large thumbnail steps.
const SOURCE_CARD_ROWS: f32 = 1.5;

/// Shows the import sources.
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let cards = [
        ("file.import", tl!("Browse files…"), tl!("Movies, audio and stills from disk"), "folder"),
        ("file.importDemoFootage", tl!("Demo footage"), tl!("Six procedural 1080p clips with sound"), "film"),
        ("file.newBarsAndTone", tl!("Bars and Tone"), tl!("SMPTE HD bars with 1 kHz reference tone"), "grid"),
    ];
    let mut card_action = None;
    // Each section applies only the events in its own pass; a measuring pass does not replay input.
    let _ = StartScreen::new(Bind::given(RecentView::List), Bind::given(RecentSort::Opened), &[])
        .layout(StartLayout::Greeting)
        .recent_rows(RecentRows::Inline)
        .offers_new(false)
        .offers_open(false)
        .max_recent(0)
        .section(StartPlace::BeforeRecent, |ui, _| {
            Stack::new().gap(Gap::CardRow).fill_width().show(ui, |ui, _| {
                // Production's page title, larger than a section heading (q842), and the cards a card row's gap under its
                // subtitle.
                Stack::new().gap(Gap::PageTitle).show(ui, |ui, _| {
                    Text::new(tl!("Import")).role(TypeRole::PageTitle).show(ui);
                    Text::new(tl!("Add media to your project. Drop files or folders anywhere in the window, or choose a source below."))
                        .shade(Shade::Muted)
                        .show(ui);
                });
                let source = keyed(&cards, |card| card.0);
                // The start page scrolls; the grid takes its full height inside it.
                // Give each source its own card with a centred icon, title and description.
                let grid = TileGrid::new(tl!("Import"))
                    .card()
                    .card_text(CardText::PresetStrong)
                    .thumb_size(ThumbSize::Large)
                    .zoom(GridZoom::Fixed(f64::from(SOURCE_CARD_GLYPHS)))
                    .aspect(SOURCE_CARD_GLYPHS / SOURCE_CARD_ROWS)
                    .detail_line()
                    .activate(ActivateOn::Click)
                    .natural_height(true);
                let result = grid.show_items(ui, &source, &mut |key, _| {
                    let card = cards.iter().find(|card| card.0 == *key);
                    if let Some((cmd, title, detail, icon)) = card {
                        Tile::new(*title).icon(IconSpec::svg(IconId::new(icon))).detail(*detail).automation_key(format!("import.{cmd}"))
                    } else {
                        Tile::new("")
                    }
                });
                for event in result.response.events {
                    if let CollectionEvent::Activate(key) = event {
                        card_action = Some(key);
                    }
                }
            });
        })
        .show(ui);
    if let Some(cmd) = card_action {
        if let Err(e) = crate::menus::invoke(app, &ctx, cmd, json!({})) {
            app.status(e);
        }
        app.ui.mode = crate::state::Mode::Edit;
    }
}
