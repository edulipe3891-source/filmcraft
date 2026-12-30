//! Editor overrides for the two suite themes behind Darkest, Dark and Light.
//! The suite still derives interaction states, contrast variants and custom highlights.

use std::sync::{Arc, LazyLock};

use craft::theme::{ColorToken, Rgba, ThemeDef, ThemeId, builtins};

use super::{APP_ID, PRO, STUDIO};

/// The two definitions are shared across windows and frames. Library themes keep their author's colours.
pub(crate) fn editor_theme(id: &ThemeId) -> Option<Arc<ThemeDef>> {
    static THEMES: LazyLock<Vec<Arc<ThemeDef>>> =
        LazyLock::new(|| builtins().iter().filter(|t| matches!(t.id.as_str(), STUDIO | PRO)).map(|t| Arc::new(editor(t))).collect());
    THEMES.iter().find(|theme| &theme.id == id).map(Arc::clone)
}

fn editor(base: &ThemeDef) -> ThemeDef {
    use ColorToken::*;
    let teal = Rgba::rgb(40, 160, 145);
    let mut theme = base.with_accent(teal);
    theme.seeds.neutral = Rgba::rgb(36, 42, 50);
    theme.seeds.status.info = teal;
    // Fold the video-specific pins (guides, caret, etc.) into this private definition so that
    // native, floating and headless windows get exactly the same colours, even without an app id.
    if let Ok(id) = craft::theme::AppId::parse(APP_ID)
        && let Some(app) = theme.apps.remove(&id)
    {
        theme.pins.dark.colors.extend(app.pins.dark.colors);
        theme.pins.light.colors.extend(app.pins.light.colors);
    }
    // Re-derive status colours from the seeds against the new surfaces.
    for token in [StatusBadFg, StatusInfoSolid, StatusInfoSolidHover, StatusInfoSolidPressed] {
        theme.pins.dark.colors.remove(&token);
    }
    theme.shape = None; // The app's sizes.json supplies the radii in both densities.
    let studio = base.id.as_str() == STUDIO;
    for (token, darkest, dark, light) in [
        // Recess the picture and timeline, lift the controls one step above the panel.
        (SurfaceBackground, 0x0d1015, 0x171b21, 0xcad2da),
        (SurfaceCanvas, 0x12161c, 0x1c2128, 0xe2e8ee),
        (SurfacePage, 0x151a20, 0x20262d, 0xeff3f6),
        (SurfaceChrome, 0x151a20, 0x20262d, 0xe8edf2),
        (SurfaceTitle, 0x151a20, 0x20262d, 0xe8edf2),
        (SurfacePanel, 0x1d2229, 0x292f37, 0xf8fafc),
        (SurfaceLane, 0x171c22, 0x222830, 0xe7edf2),
        (SurfaceSunken, 0x12171d, 0x1b2027, 0xffffff),
        (SurfaceRaised, 0x292f38, 0x333b45, 0xffffff),
        (SurfaceControl, 0x303844, 0x38424e, 0xdde5eb),
        (TextNormal, 0xe6ebf1, 0xeff3f7, 0x192532),
        (TextMuted, 0xb9c3cf, 0xcad2dc, 0x3d4b58),
        (TextFaint, 0xa8b4c2, 0xbac5d2, 0x4b5967),
        (LineDivider, 0x323a44, 0x404953, 0xd4dce3),
        (LineBorder, 0x353d48, 0x444e59, 0xc5ced7),
        (LineFrame, 0x252c35, 0x353d46, 0xd1d9e1),
        (LineControlEdge, 0x495461, 0x566271, 0xa8b5c0),
        (LineGrip, 0x7d8b9c, 0x909ead, 0x687987),
        (StateHover, 0x303945, 0x3b4652, 0xe2e9ee),
        (StatePressed, 0x3a4451, 0x46515e, 0xd2dee6),
        (StateStripe, 0x20262e, 0x2d353f, 0xf1f5f8),
        (StateSelected, 0x204341, 0x284e4b, 0xc3e7e1),
        (StateSelectedHover, 0x28504d, 0x2d5552, 0xb5ded8),
        (StateTextSelection, 0x17695f, 0x17695f, 0x146b61),
        (StateTextSelectionInk, 0xffffff, 0xffffff, 0xffffff),
        (AccentSoft, 0x1e403e, 0x234643, 0xd3eee9),
        (AccentText, 0x70d7c5, 0x7be1cf, 0x00665b),
        (AccentBorder, 0x429c8f, 0x54ad9f, 0x288278),
        (AccentSolid, 0x56c5b0, 0x60cbb8, 0x086e63),
        (AccentHover, 0x74d6c1, 0x7edcc9, 0x005e54),
        (AccentPressed, 0x43b09f, 0x4db7a7, 0x004e46),
        (AccentStrong, 0x147268, 0x147268, 0x07685e),
        (TextOnAccent, 0x092623, 0x092623, 0xffffff),
        (TextOnStrong, 0xffffff, 0xffffff, 0xffffff),
        (LineFocus, 0x4fc9b5, 0x5dd2bf, 0x087769),
        (LineFocusPick, 0x4fc9b5, 0x5dd2bf, 0x087769),
        (StatusInfoFg, 0x70d7c5, 0x7be1cf, 0x00665b),
        (StatusInfoOnNeutral, 0x70d7c5, 0x7be1cf, 0x00665b),
        (StatusInfoBg, 0x1e403e, 0x234643, 0xd3eee9),
        (StatusInfoBorder, 0x429c8f, 0x54ad9f, 0x288278),
        (DataClipNeutral, 0x394657, 0x465469, 0xcbd7e3),
    ] {
        for (pins, rgb) in [(&mut theme.pins.dark, if studio { darkest } else { dark }), (&mut theme.pins.light, light)] {
            pins.refs.remove(&token);
            let [_, r, g, b] = u32::to_be_bytes(rgb);
            pins.colors.insert(token, Rgba::rgb(r, g, b));
        }
    }
    theme
}
