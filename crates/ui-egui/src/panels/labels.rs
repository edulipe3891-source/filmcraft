//! Label colours as the Project panel and the Timeline show them.

use craft::theme::color::Srgba;
use filmcraft_engine::settings::LabelPrefs;
use filmcraft_project::{HexColor, Label};

/// The orange of a bin's folder glyph on its tile, in the Project panel and in the Media Browser: data, the one colour
/// every folder shows in, not a theme surface.
pub(crate) const FOLDER: Srgba = Srgba::rgb(237.0 / 255.0, 150.0 / 255.0, 58.0 / 255.0); // design: allow[raw-colour/const](the folder glyph's colour is data that every theme shows alike)

/// The colour of `label`, or of `custom` when it overrides the label's own.
pub(crate) fn rgba(labels: &LabelPrefs, label: Label, custom: Option<HexColor>) -> Srgba {
    swatch(custom.map_or_else(|| labels.rgb(label), |c| c.0))
}

/// On-screen stock swatches for media, tuned for the timeline's light name ink. A palette
/// edit or an explicit project colour always wins. The stored labels and export colours stay intact.
pub(crate) fn clip_rgb(labels: &LabelPrefs, label: Label, custom: Option<HexColor>) -> [u8; 3] {
    if let Some(color) = custom {
        return color.0;
    }
    let rgb = labels.rgb(label);
    if rgb != label.rgb() {
        return rgb;
    }
    match label {
        Label::Violet => [79, 82, 133],
        Label::Iris => [52, 92, 128],
        Label::Caribbean => [40, 105, 102],
        Label::Lavender => [107, 84, 132],
        Label::Cerulean => [43, 102, 126],
        Label::Forest => [67, 94, 72],
        Label::Rose => [140, 70, 86],
        Label::Mango => [145, 80, 44],
        Label::Purple => [90, 69, 129],
        Label::Blue => [55, 82, 144],
        Label::Teal => [41, 98, 83],
        Label::Magenta => [133, 67, 107],
        Label::Tan => [118, 90, 66],
        Label::Green => [69, 104, 68],
        Label::Brown => [105, 73, 54],
        Label::Yellow => [122, 100, 38],
    }
}

pub(crate) fn clip_swatch(labels: &LabelPrefs, label: Label, custom: Option<HexColor>) -> Srgba {
    swatch(clip_rgb(labels, label, custom))
}

fn swatch([r, g, b]: [u8; 3]) -> Srgba {
    Srgba::rgb(f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0)
}

/// The framework's marker colour of `label`: its index in `Label::ALL`.
pub(crate) fn marker_color(label: Label) -> craft::timeline::MarkerColor {
    craft::timeline::MarkerColor(Label::ALL.iter().position(|l| *l == label).and_then(|i| u8::try_from(i).ok()).unwrap_or(0))
}

/// The label at `color`'s index in `Label::ALL`, `None` past its end.
pub(crate) fn label_of(color: craft::timeline::MarkerColor) -> Option<Label> {
    Label::ALL.get(usize::from(color.0)).copied()
}

/// The name of `label`, translated, or the hex code of `custom` when a custom colour overrides it,
/// as production's Label column shows it (a code is not a word, so it is not translated).
pub(crate) fn name(labels: &LabelPrefs, label: Label, custom: Option<HexColor>) -> craft::ui::runtime::env::Label {
    match custom {
        Some(color) => color.hex().into(),
        None => crate::i18n::I18N.t(crate::i18n::lang(), &labels.name(label)).to_owned().into(),
    }
}

/// The name of `label` in a right-click Label menu (Project panel items, Timeline clips; #786): a name the user typed
/// is shown as typed, even when it is a word the catalog translates; a name FilmCraft ships (the built-in one, or one
/// from a built-in preset) is translated (#5569); a preset's name counts only while that preset is selected.
pub(crate) fn menu_name(labels: &LabelPrefs, label: Label) -> String {
    let name = labels.name(label);
    if labels.is_shipped_name(label) { crate::i18n::I18N.t(crate::i18n::lang(), &name).to_owned() } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft::theme::{Rgba, contrast_ratio};

    #[test]
    fn media_swatches_keep_name_contrast_and_respect_custom_colours() {
        let mut prefs = LabelPrefs::default();
        for label in Label::ALL {
            let fill = clip_swatch(&prefs, label, None).to_rgba();
            assert!(contrast_ratio(fill, Rgba::WHITE) >= 4.5, "{label:?}");
            assert_eq!(clip_rgb(&prefs, label, Some(HexColor(label.rgb()))), label.rgb());
        }
        let label = Label::Violet;
        prefs.colors.get_mut("violet").unwrap().color = "#456789".into();
        assert_eq!(clip_rgb(&prefs, label, None), prefs.rgb(label));
    }
}
