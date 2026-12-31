//! Tipografía: Manrope (títulos/display) e Inter (cuerpo/controles), ambas OFL.
//! Lucide se registra como familia de iconos vectoriales.

use egui::{FontData, FontDefinitions, FontFamily, FontId};
use std::sync::Arc;

pub const FAMILY_UI: &str = "inter-regular";
pub const FAMILY_UI_MEDIUM: &str = "inter-medium";
pub const FAMILY_UI_SEMIBOLD: &str = "inter-semibold";
pub const FAMILY_UI_BOLD: &str = "inter-bold";
pub const FAMILY_DISPLAY_SEMIBOLD: &str = "manrope-semibold";
pub const FAMILY_DISPLAY_BOLD: &str = "manrope-bold";
pub const FAMILY_DISPLAY_EXTRABOLD: &str = "manrope-extrabold";
pub const FAMILY_ICONS: &str = "lucide-icons";
/// Fallback japonés (Noto Sans JP, licencia OFL) añadido al final de cada familia de texto.
pub const FAMILY_FALLBACK_JP: &str = "noto-sans-jp";

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add(
        FAMILY_UI,
        include_bytes!("../../assets/fonts/Inter-400.ttf"),
    );
    add(
        FAMILY_UI_MEDIUM,
        include_bytes!("../../assets/fonts/Inter-500.ttf"),
    );
    add(
        FAMILY_UI_SEMIBOLD,
        include_bytes!("../../assets/fonts/Inter-600.ttf"),
    );
    add(
        FAMILY_UI_BOLD,
        include_bytes!("../../assets/fonts/Inter-700.ttf"),
    );
    add(
        FAMILY_DISPLAY_SEMIBOLD,
        include_bytes!("../../assets/fonts/Manrope-600.ttf"),
    );
    add(
        FAMILY_DISPLAY_BOLD,
        include_bytes!("../../assets/fonts/Manrope-700.ttf"),
    );
    add(
        FAMILY_DISPLAY_EXTRABOLD,
        include_bytes!("../../assets/fonts/Manrope-800.ttf"),
    );
    add(
        FAMILY_ICONS,
        include_bytes!("../../assets/icons/lucide.ttf"),
    );
    // Fallback para japonés (kanji, hiragana y katakana) y símbolos: Noto Sans JP (OFL).
    // Solo se usa cuando la tipografía principal no tiene el glifo.
    add(
        FAMILY_FALLBACK_JP,
        include_bytes!("../../assets/fonts/NotoSansJP.ttf"),
    );

    for family in [
        FAMILY_UI,
        FAMILY_UI_MEDIUM,
        FAMILY_UI_SEMIBOLD,
        FAMILY_UI_BOLD,
        FAMILY_DISPLAY_SEMIBOLD,
        FAMILY_DISPLAY_BOLD,
        FAMILY_DISPLAY_EXTRABOLD,
    ] {
        fonts.families.insert(
            FontFamily::Name(family.into()),
            vec![family.to_owned(), FAMILY_FALLBACK_JP.to_owned()],
        );
    }
    fonts.families.insert(
        FontFamily::Name(FAMILY_ICONS.into()),
        vec![FAMILY_ICONS.to_owned()],
    );
    // Familias por defecto de egui: Inter como base con fallback japonés.
    fonts.families.insert(
        FontFamily::Proportional,
        vec![
            FAMILY_UI.to_owned(),
            FAMILY_UI_MEDIUM.to_owned(),
            FAMILY_FALLBACK_JP.to_owned(),
        ],
    );
    fonts.families.insert(
        FontFamily::Monospace,
        vec![
            FAMILY_UI_MEDIUM.to_owned(),
            FAMILY_UI.to_owned(),
            FAMILY_FALLBACK_JP.to_owned(),
        ],
    );
    ctx.set_fonts(fonts);
}

fn fid(family: &str, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(family.into()))
}

// Cuerpo / interfaz (Inter)
pub fn regular(size: f32) -> FontId {
    fid(FAMILY_UI, size)
}
pub fn medium(size: f32) -> FontId {
    fid(FAMILY_UI_MEDIUM, size)
}
pub fn semibold(size: f32) -> FontId {
    fid(FAMILY_UI_SEMIBOLD, size)
}
pub fn bold(size: f32) -> FontId {
    fid(FAMILY_UI_BOLD, size)
}

// Títulos / display (Manrope)
pub fn display_semibold(size: f32) -> FontId {
    fid(FAMILY_DISPLAY_SEMIBOLD, size)
}
pub fn display_bold(size: f32) -> FontId {
    fid(FAMILY_DISPLAY_BOLD, size)
}
pub fn display_extrabold(size: f32) -> FontId {
    fid(FAMILY_DISPLAY_EXTRABOLD, size)
}

pub fn icons(size: f32) -> FontId {
    fid(FAMILY_ICONS, size)
}

/// Escala tipográfica documentada (AGENTS.md).
pub const T_CAPTION: f32 = 11.0;
pub const T_SMALL: f32 = 12.0;
pub const T_LABEL: f32 = 13.0;
pub const T_BODY: f32 = 14.0;
pub const T_LEAD: f32 = 16.0;
pub const T_H3: f32 = 18.0;
pub const T_H2: f32 = 22.0;
pub const T_H1: f32 = 28.0;
pub const T_TITLE: f32 = 36.0;
pub const T_DISPLAY: f32 = 48.0;
