use egui::epaint::text::VariationCoords;
use egui::{Context, FontData, FontDefinitions, FontFamily, FontId};
use std::path::PathBuf;
use std::sync::Arc;

const ICONS: &str = "fluent_icons";
const SEMIBOLD: &str = "semibold";

/// Segoe Fluent Icons, the symbol font of Windows 11.
pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

fn load(candidates: &[&str]) -> Option<FontData> {
    let windows = std::env::var_os("WINDIR").map_or_else(|| r"C:\Windows".into(), PathBuf::from);
    candidates.iter().find_map(|name| {
        let bytes = std::fs::read(windows.join("Fonts").join(name)).ok()?;
        Some(FontData::from_owned(bytes))
    })
}

/// Use the fonts of the system, so text looks the same as in every other Windows app.
pub fn install_system_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, data: FontData| {
        fonts.font_data.insert(name.to_owned(), Arc::new(data));
        name.to_owned()
    };

    // The variable font contains all weights. "opsz" picks the shapes made for small text.
    let variation = |weight: f32| VariationCoords::new([(b"wght", weight), (b"opsz", 10.5)]);
    let mut regular = Vec::new();
    let mut bold = Vec::new();
    if let Some(data) = load(&["SegUIVar.ttf"]) {
        let mut heavy = data.clone();
        let mut normal = data;
        normal.tweak.coords = variation(400.0);
        heavy.tweak.coords = variation(600.0);
        regular.push(add("segoe_ui_variable", normal));
        bold.push(add("segoe_ui_variable_semibold", heavy));
    } else {
        if let Some(data) = load(&["segoeui.ttf"]) {
            regular.push(add("segoe_ui", data));
        }
        if let Some(data) = load(&["seguisb.ttf", "segoeuib.ttf"]) {
            bold.push(add("segoe_ui_semibold", data));
        }
    }

    // File names can be in any language, so add the fonts Windows falls back to.
    let mut fallbacks = Vec::new();
    for (name, files) in [
        ("fallback_latin", &["segoeui.ttf"][..]),
        ("fallback_symbols", &["seguisym.ttf"]),
        ("fallback_japanese", &["YuGothR.ttc", "msgothic.ttc"]),
        ("fallback_chinese", &["msyh.ttc", "msjh.ttc"]),
        ("fallback_korean", &["malgun.ttf"]),
        ("fallback_thai", &["LeelawUI.ttf"]),
        ("fallback_indic", &["Nirmala.ttc", "Nirmala.ttf"]),
    ] {
        if let Some(data) = load(files) {
            fallbacks.push(add(name, data));
        }
    }
    let mono = load(&["CascadiaMono.ttf", "consola.ttf"]).map(|data| add("mono", data));
    let icons = load(&["SegoeIcons.ttf", "segmdl2.ttf"]).map(|data| add(ICONS, data));

    let defaults = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let family = |first: Vec<String>| -> Vec<String> {
        let all = first.into_iter().chain(fallbacks.iter().cloned());
        all.chain(defaults.iter().cloned()).collect()
    };
    if bold.is_empty() {
        bold = regular.clone();
    }
    let monospace = family(mono.into_iter().collect());
    let icon_family = family(icons.into_iter().collect());
    fonts
        .families
        .insert(FontFamily::Proportional, family(regular));
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD.into()), family(bold));
    fonts.families.insert(FontFamily::Monospace, monospace);
    fonts
        .families
        .insert(FontFamily::Name(ICONS.into()), icon_family);
    ctx.set_fonts(fonts);
}
