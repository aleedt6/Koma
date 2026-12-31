//! Botones propios dibujados con `egui::Painter`: estados hover/press animados,
//! foco visible y tamaños contenidos (nada de botones desproporcionados).

use crate::ui::animations::hover_factor;
use crate::ui::{icons, theme, typography};
use egui::{Color32, CursorIcon, Response, Sense, Stroke, Ui, Vec2};

/// Separación entre icono y etiqueta dentro de un botón (puntos).
const BUTTON_ICON_GAP: f32 = 8.0;

fn button_pad_x(kind: ButtonKind) -> f32 {
    match kind {
        ButtonKind::Ghost => 12.0,
        ButtonKind::Danger => 10.0,
        _ => 18.0,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonKind {
    /// Botón principal claro (texto oscuro). Para la acción principal de cada pantalla.
    Primary,
    /// Superficie elevada con borde sutil.
    Secondary,
    /// Sin fondo hasta hover (navegación, acciones terciarias).
    Ghost,
    /// Acento bermellón (acción de reproducción en contexto).
    Accent,
    /// Acción destructiva o de quitar.
    Danger,
}

pub struct Button<'a> {
    label: &'a str,
    icon: Option<&'a str>,
    icon_after: Option<&'a str>,
    kind: ButtonKind,
    height: f32,
    min_width: f32,
    enabled: bool,
    tooltip: Option<&'a str>,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str, kind: ButtonKind) -> Self {
        Self {
            label,
            icon: None,
            icon_after: None,
            kind,
            height: 38.0,
            min_width: 0.0,
            enabled: true,
            tooltip: None,
        }
    }
    pub fn primary(label: &'a str) -> Self {
        Self::new(label, ButtonKind::Primary)
    }
    pub fn secondary(label: &'a str) -> Self {
        Self::new(label, ButtonKind::Secondary)
    }
    pub fn ghost(label: &'a str) -> Self {
        Self::new(label, ButtonKind::Ghost)
    }
    pub fn accent(label: &'a str) -> Self {
        Self::new(label, ButtonKind::Accent)
    }
    pub fn danger(label: &'a str) -> Self {
        Self::new(label, ButtonKind::Danger)
    }
    pub fn icon(mut self, glyph: &'a str) -> Self {
        self.icon = Some(glyph);
        self
    }
    pub fn icon_after(mut self, glyph: &'a str) -> Self {
        self.icon_after = Some(glyph);
        self
    }
    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }
    pub fn min_width(mut self, w: f32) -> Self {
        self.min_width = w;
        self
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub fn tooltip(mut self, text: &'a str) -> Self {
        self.tooltip = Some(text);
        self
    }

    /// Ancho exacto que ocupará el botón con la tipografía y los tokens actuales. Permite
    /// centrar filas de botones propias sin anchos mágicos que se desalineen.
    pub fn measure(&self, ui: &Ui) -> f32 {
        let font = typography::semibold(13.5);
        let text_w = ui
            .painter()
            .layout_no_wrap(self.label.to_owned(), font, Color32::WHITE)
            .size()
            .x;
        let icons_w = (self.icon.is_some() as i32 + self.icon_after.is_some() as i32) as f32
            * (theme::ICON_SM + BUTTON_ICON_GAP);
        let natural_w = button_pad_x(self.kind) * 2.0 + icons_w + text_w;
        natural_w.max(self.min_width).max(self.height)
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let reduced = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(egui::Id::unique("reduced_motion")))
            .unwrap_or(false);
        let font = typography::semibold(13.5);
        let icon_size = theme::ICON_SM;
        let gap = BUTTON_ICON_GAP;
        let text_w = ui
            .painter()
            .layout_no_wrap(self.label.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x;
        let has_icon = self.icon.is_some();
        let has_after = self.icon_after.is_some();
        let icons_w = (has_icon as i32 + has_after as i32) as f32 * (icon_size + gap);
        let width = self.measure(ui);

        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, self.height), sense);
        let resp = if let Some(t) = self.tooltip {
            resp.on_hover_text(t)
        } else if self.enabled {
            resp.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            resp
        };
        let hovered = resp.hovered() && self.enabled;
        let hover = hover_factor(ui, resp.id.with("btn-hover"), hovered, reduced);
        let pressed_now = resp.is_pointer_button_down_on() && self.enabled;
        let press = hover_factor(ui, resp.id.with("btn-press"), pressed_now, reduced);

        let (bg, fg, stroke, border) = match self.kind {
            ButtonKind::Primary => {
                let base = Color32::from_rgb(0xF3, 0xF0, 0xEA);
                let hv = Color32::from_rgb(0xFF, 0xFF, 0xFF);
                let pr = theme::mix(base, Color32::from_rgb(0xC9, 0xC4, 0xBB), 0.55);
                (
                    theme::mix(theme::mix(base, hv, hover), pr, press),
                    theme::TEXT_INVERSE,
                    Stroke::NONE,
                    false,
                )
            }
            ButtonKind::Accent => {
                let base = theme::mix(theme::ACCENT, theme::ACCENT_HOVER, hover);
                let bg = theme::mix(base, theme::ACCENT_PRESSED, press);
                (bg, Color32::from_rgb(0xFF, 0xF8, 0xF5), Stroke::NONE, false)
            }
            ButtonKind::Secondary => {
                let base = theme::mix(theme::SURFACE_2, theme::SURFACE_3, hover);
                let bg = theme::mix(base, theme::SURFACE_4, press);
                (bg, theme::TEXT, Stroke::new(1.0, theme::LINE), true)
            }
            ButtonKind::Ghost => {
                let a = (hover * 0.08 + press * 0.06).clamp(0.0, 0.16);
                (
                    theme::with_alpha(theme::TEXT, a),
                    theme::mix(
                        theme::TEXT_SECONDARY,
                        theme::TEXT,
                        hover.max(0.4 * (resp.hovered() as u8) as f32),
                    ),
                    Stroke::NONE,
                    false,
                )
            }
            ButtonKind::Danger => {
                let a = hover * 0.12 + press * 0.06;
                (
                    theme::with_alpha(theme::DANGER, a),
                    theme::DANGER,
                    Stroke::NONE,
                    false,
                )
            }
        };
        let (bg, fg) = if self.enabled {
            (bg, fg)
        } else {
            (
                theme::with_alpha(theme::TEXT, 0.04),
                theme::with_alpha(theme::TEXT_MUTED, 0.7),
            )
        };

        let painter = ui.painter();
        let radius = theme::rounded(theme::R_MD);
        if bg.a() > 0 {
            // Pulsación: leve reducción interna (no mueve el layout).
            let inset = press * 0.75;
            let draw_rect = rect.shrink(inset);
            painter.rect_filled(draw_rect, radius, bg);
        }
        if border && self.enabled {
            painter.rect_stroke(
                rect.shrink(press * 0.75),
                radius,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        if resp.has_focus() {
            painter.rect_stroke(
                rect.expand(1.5),
                theme::rounded(theme::R_MD + 1),
                Stroke::new(1.5, theme::ACCENT),
                egui::StrokeKind::Outside,
            );
        }
        // Contenido: icono + etiqueta centrados.
        let content_w = icons_w + text_w;
        let start_x = rect.center().x - content_w * 0.5;
        let cy = rect.center().y;
        let mut x = start_x;
        if let Some(g) = self.icon {
            icons::paint(
                painter,
                g,
                egui::pos2(x + icon_size * 0.5, cy),
                icon_size,
                fg,
            );
            x += icon_size + gap;
        }
        painter.text(
            egui::pos2(x, cy),
            egui::Align2::LEFT_CENTER,
            self.label,
            font,
            fg,
        );
        if let Some(g) = self.icon_after {
            x += text_w + gap;
            icons::paint(
                painter,
                g,
                egui::pos2(x + icon_size * 0.5, cy),
                icon_size,
                fg,
            );
        }
        resp
    }
}

/// Botón de icono cuadrado, discreto. `active` lo resalta con el acento.
pub fn icon_button(
    ui: &mut Ui,
    glyph: &str,
    box_size: f32,
    icon_size: f32,
    active: bool,
    tooltip: Option<&str>,
) -> Response {
    let reduced = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::unique("reduced_motion")))
        .unwrap_or(false);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(box_size), Sense::click());
    let resp = if let Some(t) = tooltip {
        resp.on_hover_text(t)
    } else {
        resp
    };
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = hover_factor(ui, resp.id.with("ib-hover"), resp.hovered(), reduced);
    let press = hover_factor(
        ui,
        resp.id.with("ib-press"),
        resp.is_pointer_button_down_on(),
        reduced,
    );
    let a = (hover * 0.09 + press * 0.05).clamp(0.0, 0.16);
    if a > 0.002 {
        ui.painter().rect_filled(
            rect.shrink(press * 0.6),
            theme::rounded(theme::R_MD),
            theme::with_alpha(theme::TEXT, a),
        );
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(1.0),
            theme::rounded(theme::R_MD + 1),
            Stroke::new(1.5, theme::ACCENT),
            egui::StrokeKind::Outside,
        );
    }
    let color = if active {
        theme::ACCENT
    } else {
        theme::mix(theme::TEXT_SECONDARY, theme::TEXT, hover)
    };
    icons::paint_in(ui.painter(), glyph, rect, icon_size, color);
    resp
}

/// Botón de icono circular con fondo translúcido (controles del reproductor).
pub fn round_icon_button(
    ui: &mut Ui,
    glyph: &str,
    box_size: f32,
    icon_size: f32,
    emphasis: bool,
    tooltip: Option<&str>,
) -> Response {
    let reduced = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::unique("reduced_motion")))
        .unwrap_or(false);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(box_size), Sense::click());
    let resp = if let Some(t) = tooltip {
        resp.on_hover_text(t)
    } else {
        resp
    };
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = hover_factor(ui, resp.id.with("rib-hover"), resp.hovered(), reduced);
    let press = hover_factor(
        ui,
        resp.id.with("rib-press"),
        resp.is_pointer_button_down_on(),
        reduced,
    );
    let painter = ui.painter();
    let (bg, fg) = if emphasis {
        let base = theme::mix(Color32::from_rgb(0xF3, 0xF0, 0xEA), Color32::WHITE, hover);
        let bg = theme::mix(base, Color32::from_rgb(0xCF, 0xCA, 0xC2), press);
        (bg, theme::TEXT_INVERSE)
    } else {
        let bg = theme::with_alpha(Color32::from_rgb(0x18, 0x18, 0x1C), 0.62 + 0.18 * hover);
        (bg, theme::mix(theme::TEXT, Color32::WHITE, hover))
    };
    let r = rect.shrink(press * 0.8);
    painter.circle_filled(r.center(), r.width() * 0.5, bg);
    icons::paint_in(ui.painter(), glyph, r, icon_size, fg);
    resp
}
