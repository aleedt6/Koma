//! Sistema visual de Koma: grafito cálido + acento bermellón (shu-iro).
//! Todos los colores, radios y espaciados nacen aquí (ver AGENTS.md).

use egui::{Color32, CornerRadius, Shadow, Stroke, TextStyle, ThemePreference, Visuals};

// ------------------------------------------------------------------ paleta
pub const BG: Color32 = Color32::from_rgb(0x0C, 0x0C, 0x0E);
pub const SURFACE_1: Color32 = Color32::from_rgb(0x13, 0x13, 0x16);
pub const SURFACE_2: Color32 = Color32::from_rgb(0x1A, 0x1A, 0x1F);
pub const SURFACE_3: Color32 = Color32::from_rgb(0x24, 0x24, 0x2A);
pub const SURFACE_4: Color32 = Color32::from_rgb(0x2E, 0x2E, 0x35);

pub const TEXT: Color32 = Color32::from_rgb(0xF3, 0xF0, 0xEA);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xA6, 0xA2, 0x9C);
/// Texto atenuado con contraste suficiente sobre `BG` (≥ 4.5:1) para metadatos de 12 px.
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x8A, 0x86, 0x80);
pub const TEXT_INVERSE: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);
/// Texto secundario sobre vídeo/imágenes (barras del reproductor): más claro que
/// `TEXT_SECONDARY` para mantener contraste ≥ 4.5:1 incluso sobre fotogramas blancos.
pub const TEXT_ON_MEDIA_SECONDARY: Color32 = Color32::from_rgb(0xD2, 0xCE, 0xC8);

pub const ACCENT: Color32 = Color32::from_rgb(0xE8, 0x56, 0x3F);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0xF2, 0x6C, 0x56);
pub const ACCENT_PRESSED: Color32 = Color32::from_rgb(0xCC, 0x47, 0x33);
pub const DANGER: Color32 = Color32::from_rgb(0xE5, 0x6B, 0x5E);
pub const SUCCESS: Color32 = Color32::from_rgb(0x74, 0xB9, 0x8C);

/// Botón primario claro (texto oscuro) y sus estados.
pub const PRIMARY_BG: Color32 = TEXT;
pub const PRIMARY_HOVER: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const PRIMARY_PRESSED: Color32 = Color32::from_rgb(0xC9, 0xC4, 0xBB);
/// Superficies oscuras translúcidas sobre vídeo (OSD, saltar, siguiente episodio).
pub const MEDIA_SURFACE: Color32 = Color32::from_rgb(12, 12, 14);
pub const MEDIA_SURFACE_DEEP: Color32 = Color32::from_rgb(10, 10, 12);
pub const MEDIA_CHROME_BUTTON: Color32 = Color32::from_rgb(24, 24, 28);
/// Sombra cálida del fondo en héroe/ficha sin banner.
pub const WARM_SHADE: Color32 = Color32::from_rgb(0x14, 0x0E, 0x0D);
/// Texto de error sobre avisos (toast) oscuros.
pub const TOAST_ERROR_TEXT: Color32 = Color32::from_rgb(0xFF, 0xD9, 0xD3);

/// Línea sutil (7 % blanco).
pub const LINE: Color32 = Color32::from_rgba_premultiplied(18, 18, 18, 18);
/// Línea de énfasis (13 % blanco).
pub const LINE_STRONG: Color32 = Color32::from_rgba_premultiplied(33, 33, 33, 33);
/// Fondo del acento al 14 %.
pub const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(32, 12, 9, 36);

// ------------------------------------------------------------ espaciado / radios
pub const SP_1: f32 = 4.0;
pub const SP_2: f32 = 8.0;
pub const SP_3: f32 = 12.0;
pub const SP_4: f32 = 16.0;
pub const SP_5: f32 = 20.0;
pub const SP_6: f32 = 24.0;
pub const SP_8: f32 = 32.0;
pub const SP_10: f32 = 40.0;
pub const SP_14: f32 = 56.0;
pub const SP_16: f32 = 64.0;

pub const R_SM: u8 = 6;
pub const R_MD: u8 = 8;
pub const R_LG: u8 = 12;
pub const R_XL: u8 = 16;

pub const NAV_HEIGHT: f32 = 64.0;
pub const CONTENT_MAX_WIDTH: f32 = 1560.0;
pub const SIDE_PADDING: f32 = 40.0;

// ------------------------------------------------------- tokens de componentes
/// Tamaños de icono coherentes en toda la aplicación (puntos lógicos).
pub const ICON_XS: f32 = 14.0;
pub const ICON_SM: f32 = 16.0;
pub const ICON_MD: f32 = 18.0;
pub const ICON_LG: f32 = 20.0;
pub const ICON_XL: f32 = 34.0;
/// Alturas de botón y control.
pub const BTN_SM: f32 = 30.0;
pub const BTN_MD: f32 = 38.0;
pub const BTN_LG: f32 = 44.0;
pub const INPUT_HEIGHT: f32 = 44.0;
pub const FILTER_HEIGHT: f32 = 34.0;
/// Opacidades de texto atenuado / estados deshabilitados.
pub const OPACITY_MUTED: f32 = 0.62;
pub const OPACITY_DISABLED: f32 = 0.42;

// ------------------------------------------------------------------ utilidades

/// Color con alfa multiplicado (no premultiplicado en la entrada).
pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        c.r(),
        c.g(),
        c.b(),
        (a.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// Interpolación lineal entre dos colores (en espacio sRGB, suficiente para la UI).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

pub fn rounded(r: u8) -> CornerRadius {
    CornerRadius::same(r)
}

pub fn shadow_soft() -> Shadow {
    Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(110),
    }
}

pub fn shadow_popup() -> Shadow {
    Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(160),
    }
}

/// Márgenes laterales y ancho útil del contenido centrado (máximo `CONTENT_MAX_WIDTH`).
/// Todas las pantallas comparten esta misma geometría.
pub fn content_metrics(width: f32) -> (f32, f32) {
    let side = if width > CONTENT_MAX_WIDTH + 2.0 * SIDE_PADDING {
        (width - CONTENT_MAX_WIDTH) * 0.5
    } else {
        SIDE_PADDING
    };
    (side, (width - 2.0 * side).max(240.0))
}

/// Instala tema oscuro, estilos de widgets y tipografía base de egui.
pub fn install(ctx: &egui::Context) {
    ctx.set_theme(ThemePreference::Dark);

    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE_2;
    visuals.window_stroke = Stroke::new(1.0, LINE_STRONG);
    visuals.window_corner_radius = CornerRadius::same(R_XL);
    visuals.menu_corner_radius = CornerRadius::same(R_LG);
    visuals.extreme_bg_color = BG;
    visuals.faint_bg_color = SURFACE_2;
    visuals.override_text_color = Some(TEXT);
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = ACCENT_HOVER;
    visuals.error_fg_color = DANGER;
    visuals.selection.bg_fill = with_alpha(ACCENT, 0.35);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT_HOVER);
    visuals.window_shadow = shadow_popup();
    visuals.popup_shadow = shadow_popup();

    // Widgets: sin el aspecto por defecto de egui; la mayoría de controles son propios.
    let w = &mut visuals.widgets;
    w.noninteractive.bg_fill = SURFACE_1;
    w.noninteractive.weak_bg_fill = SURFACE_1;
    w.noninteractive.bg_stroke = Stroke::NONE;
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    w.noninteractive.corner_radius = CornerRadius::same(R_MD);

    w.inactive.bg_fill = SURFACE_2;
    w.inactive.weak_bg_fill = SURFACE_2;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    w.inactive.corner_radius = CornerRadius::same(R_MD);

    w.hovered.bg_fill = SURFACE_3;
    w.hovered.weak_bg_fill = SURFACE_3;
    w.hovered.bg_stroke = Stroke::NONE;
    w.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    w.hovered.corner_radius = CornerRadius::same(R_MD);
    w.hovered.expansion = 0.0;

    w.active.bg_fill = SURFACE_4;
    w.active.weak_bg_fill = SURFACE_4;
    w.active.bg_stroke = Stroke::NONE;
    w.active.fg_stroke = Stroke::new(1.0, TEXT);
    w.active.corner_radius = CornerRadius::same(R_MD);
    w.active.expansion = 0.0;

    w.open.bg_fill = SURFACE_3;
    w.open.weak_bg_fill = SURFACE_3;
    w.open.bg_stroke = Stroke::NONE;
    w.open.fg_stroke = Stroke::new(1.0, TEXT);
    w.open.corner_radius = CornerRadius::same(R_MD);

    visuals.indent_has_left_vline = false;

    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();
        style.text_styles = [
            (TextStyle::Small, crate::ui::typography::regular(12.0)),
            (TextStyle::Body, crate::ui::typography::regular(14.0)),
            (TextStyle::Button, crate::ui::typography::medium(14.0)),
            (
                TextStyle::Heading,
                crate::ui::typography::display_bold(22.0),
            ),
            (TextStyle::Monospace, crate::ui::typography::medium(13.0)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(SP_2, SP_2);
        style.spacing.button_padding = egui::vec2(SP_3, SP_2);
        style.spacing.window_margin = egui::Margin::same(16);
        style.spacing.menu_margin = egui::Margin::same(8);
        style.spacing.indent = 16.0;
        style.spacing.scroll.floating = true;
        style.spacing.scroll.bar_width = 6.0;
        style.spacing.scroll.handle_min_length = 36.0;
        style.spacing.scroll.bar_inner_margin = 4.0;
        style.spacing.scroll.bar_outer_margin = 2.0;
        style.spacing.scroll.floating_width = 6.0;
        // La barra flota sobre el contenido sin reservar una franja (el héroe ocupa todo el ancho).
        style.spacing.scroll.floating_allocated_width = 0.0;
        style.spacing.scroll.foreground_color = false;
        style.spacing.scroll.dormant_background_opacity = 0.0;
        style.spacing.scroll.active_background_opacity = 0.25;
        style.spacing.scroll.interact_background_opacity = 0.35;
        style.spacing.scroll.dormant_handle_opacity = 0.0;
        style.spacing.scroll.active_handle_opacity = 0.55;
        style.spacing.scroll.interact_handle_opacity = 0.85;
        style.interaction.tooltip_delay = 0.35;
        style.interaction.show_tooltips_only_when_still = true;
        style.interaction.selectable_labels = false;
    });
}
