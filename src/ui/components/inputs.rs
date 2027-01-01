//! Controles propios: campo de búsqueda, slider, interruptor, chips, progreso y popovers.

use crate::ui::animations::{self, hover_factor, Anim, Easing};
use crate::ui::{icons, theme, typography};
use egui::{
    Align2, Color32, CursorIcon, Id, InnerResponse, Margin, Order, Rect, Response, Sense, Stroke,
    Ui, Vec2,
};

#[derive(Debug)]
pub struct SearchFieldResponse {
    pub response: Response,
    pub changed: bool,
    pub cleared: bool,
}

/// Campo de búsqueda con icono, placeholder y botón de limpiar.
/// Devuelve `changed` cuando el texto cambió en este frame (escritura, pegado o limpiar).
#[allow(clippy::too_many_arguments)]
pub fn search_field(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    value: &mut String,
    placeholder: &str,
    width: f32,
    height: f32,
    request_focus: bool,
) -> SearchFieldResponse {
    let id = ui.scope_id().with(id_salt);
    let has_value = !value.is_empty();
    let text_id = id.with("text");
    let focused_before = ui.ctx().memory(|m| m.has_focus(text_id));

    let (layout_rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let radius = theme::rounded(theme::R_MD);
    {
        let painter = ui.painter_at(layout_rect);
        painter.rect_filled(layout_rect, radius, theme::SURFACE_1);
        painter.rect_stroke(
            layout_rect,
            radius,
            Stroke::new(
                if focused_before { 1.2 } else { 1.0 },
                if focused_before {
                    theme::ACCENT
                } else {
                    theme::LINE
                },
            ),
            egui::StrokeKind::Inside,
        );
        icons::paint(
            &painter,
            icons::SEARCH,
            egui::pos2(layout_rect.left() + 22.0, layout_rect.center().y),
            17.0,
            if focused_before {
                theme::TEXT
            } else {
                theme::TEXT_MUTED
            },
        );
    }

    let left_pad = 42.0;
    let right_pad = if has_value { 40.0 } else { 16.0 };
    let inner = Rect::from_min_max(
        egui::pos2(layout_rect.left() + left_pad, layout_rect.top()),
        egui::pos2(layout_rect.right() - right_pad, layout_rect.bottom()),
    );
    let text_font = typography::regular(14.5);
    // Altura real de la fila de texto: el margen interior vertical se calcula a partir de
    // ella para que el texto quede exactamente centrado en el campo a cualquier zoom.
    let row_h = ui.fonts_mut(|f| f.row_height(&text_font));
    let margin_y = (((height - row_h) * 0.5).round() as i32).clamp(0, 127) as i8;
    let text_resp = {
        let mut edit_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(*ui.layout()));
        // Ojo: `.frame(Frame::NONE)` hace que egui 0.38 ignore `.margin(...)`; el margen
        // debe ir dentro del propio `Frame` para que el texto no quede pegado arriba.
        let edit = egui::TextEdit::singleline(value)
            .id(text_id)
            .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(0, margin_y)))
            .font(text_font.clone())
            .text_color(theme::TEXT)
            .hint_text(
                egui::RichText::new(placeholder)
                    .font(text_font)
                    .color(theme::TEXT_MUTED),
            )
            .desired_width(inner.width())
            .min_size(Vec2::new(inner.width(), height))
            .align(Align2::LEFT_CENTER);
        edit_ui.add(edit)
    };
    if request_focus && !text_resp.has_focus() {
        text_resp.request_focus();
    }
    let focused = text_resp.has_focus();
    if focused != focused_before {
        let painter = ui.painter_at(layout_rect);
        painter.rect_stroke(
            layout_rect,
            radius,
            Stroke::new(
                if focused { 1.2 } else { 1.0 },
                if focused { theme::ACCENT } else { theme::LINE },
            ),
            egui::StrokeKind::Inside,
        );
        if focused {
            ui.ctx().request_repaint();
        }
    }

    let mut cleared = false;
    if has_value {
        let clear_rect = Rect::from_center_size(
            egui::pos2(layout_rect.right() - 24.0, layout_rect.center().y),
            Vec2::splat(28.0),
        );
        let clear_resp = ui.interact(clear_rect, id.with("clear"), Sense::click());
        if clear_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if clear_resp.clicked() {
            value.clear();
            cleared = true;
            text_resp.request_focus();
        }
        let hov = clear_resp.hovered();
        if hov {
            ui.painter().circle_filled(
                clear_rect.center(),
                12.0,
                theme::with_alpha(theme::TEXT, 0.08),
            );
        }
        icons::paint_in(
            ui.painter(),
            icons::X,
            clear_rect,
            15.0,
            if hov { theme::TEXT } else { theme::TEXT_MUTED },
        );
    }

    SearchFieldResponse {
        changed: cleared || text_resp.changed(),
        response: text_resp,
        cleared,
    }
}

#[derive(Debug, Clone)]
pub struct SliderResponse {
    pub changed: bool,
    pub drag_started: bool,
    pub drag_stopped: bool,
    pub response: Response,
}

#[derive(Debug, Clone, Copy)]
pub struct SliderStyle {
    pub track_height: f32,
    pub track_hover_height: f32,
    pub handle_radius: f32,
    pub show_handle: bool,
    pub track_color: Color32,
    pub fill_color: Color32,
}

impl SliderStyle {
    pub fn progress() -> Self {
        Self {
            track_height: 4.0,
            track_hover_height: 6.0,
            handle_radius: 6.0,
            show_handle: true,
            track_color: theme::with_alpha(theme::TEXT, 0.18),
            fill_color: theme::ACCENT,
        }
    }
    pub fn volume() -> Self {
        Self {
            track_height: 3.0,
            track_hover_height: 4.5,
            handle_radius: 5.0,
            show_handle: true,
            track_color: theme::with_alpha(theme::TEXT, 0.22),
            fill_color: theme::TEXT,
        }
    }
}

/// Slider horizontal dentro de `rect` (el llamador asigna el espacio).
pub fn slider_in_rect(
    ui: &mut Ui,
    id: Id,
    value: &mut f64,
    min: f64,
    max: f64,
    rect: Rect,
    style: SliderStyle,
) -> SliderResponse {
    let reduced = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(Id::unique("reduced_motion")))
        .unwrap_or(false);
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let active = resp.hovered() || resp.dragged() || resp.is_pointer_button_down_on();
    let hover = hover_factor(ui, id.with("sl-hover"), active, reduced);
    let mut changed = false;
    let span = (max - min).max(f64::EPSILON);
    let mut frac = ((*value - min) / span).clamp(0.0, 1.0) as f32;
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
            let new_val = min + t as f64 * span;
            if (new_val - *value).abs() > f64::EPSILON {
                *value = new_val;
                changed = true;
            }
            frac = t;
        }
    }
    let painter = ui.painter();
    let cy = rect.center().y;
    let th = style.track_height + (style.track_hover_height - style.track_height) * hover;
    let track = Rect::from_min_max(
        egui::pos2(rect.left(), cy - th * 0.5),
        egui::pos2(rect.right(), cy + th * 0.5),
    );
    let radius = egui::CornerRadius::same((th * 0.5).round().clamp(1.0, 255.0) as u8);
    painter.rect_filled(track, radius, style.track_color);
    let x = rect.left() + frac * rect.width();
    if x > rect.left() + 0.5 {
        let filled = Rect::from_min_max(track.min, egui::pos2(x, track.bottom()));
        painter.rect_filled(filled, radius, style.fill_color);
    }
    if style.show_handle && (hover > 0.01 || resp.dragged()) {
        let r = style.handle_radius * (0.7 + 0.3 * hover) * if resp.dragged() { 1.15 } else { 1.0 };
        painter.circle_filled(egui::pos2(x, cy), r + 2.0, Color32::from_black_alpha(70));
        painter.circle_filled(egui::pos2(x, cy), r, theme::TEXT);
    }
    SliderResponse {
        changed,
        drag_started: resp.drag_started(),
        drag_stopped: resp.drag_stopped(),
        response: resp,
    }
}

/// Interruptor propio (on/off) con animación de la perilla.
pub fn toggle(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    value: &mut bool,
) -> Response {
    let reduced = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(Id::unique("reduced_motion")))
        .unwrap_or(false);
    let id = ui.scope_id().with(id_salt);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(42.0, 24.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *value = !*value;
    }
    let now = ui.input(|i| i.time);
    let mut anim = ui
        .ctx()
        .data(|d| d.get_temp::<Anim>(id.with("anim")))
        .unwrap_or_else(|| Anim::new(if *value { 1.0 } else { 0.0 }));
    anim.animate_to(
        if *value { 1.0 } else { 0.0 },
        now,
        animations::D_MENU,
        Easing::EaseOut,
        reduced,
    );
    let t = anim.update(now);
    if anim.active {
        ui.ctx().request_repaint();
    }
    ui.ctx().data_mut(|d| d.insert_temp(id.with("anim"), anim));
    let painter = ui.painter();
    let bg = theme::mix(theme::SURFACE_3, theme::ACCENT, t);
    painter.rect_filled(rect, egui::CornerRadius::same(12), bg);
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(1.5),
            egui::CornerRadius::same(13),
            Stroke::new(1.5, theme::ACCENT_HOVER),
            egui::StrokeKind::Outside,
        );
    }
    let x = egui::lerp((rect.left() + 12.0)..=(rect.right() - 12.0), t);
    painter.circle_filled(egui::pos2(x, rect.center().y), 8.5, theme::TEXT);
    resp
}

/// Etiqueta compacta y discreta (géneros, metadatos). Sin aspecto de píldora decorativa.
pub fn chip(ui: &mut Ui, label: &str) -> Response {
    let font = typography::medium(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), theme::TEXT_SECONDARY);
    let size = Vec2::new(galley.size().x + 20.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, theme::rounded(theme::R_SM), theme::SURFACE_2);
    painter.rect_stroke(
        rect,
        theme::rounded(theme::R_SM),
        Stroke::new(1.0, theme::LINE),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y * 0.5),
        galley,
        theme::TEXT_SECONDARY,
    );
    resp
}

/// Barra de progreso fina no interactiva.
pub fn progress_bar(
    painter: &egui::Painter,
    rect: Rect,
    fraction: f32,
    track: Color32,
    fill: Color32,
) {
    let radius = egui::CornerRadius::same((rect.height() * 0.5).round().clamp(1.0, 255.0) as u8);
    painter.rect_filled(rect, radius, track);
    let f = fraction.clamp(0.0, 1.0);
    if f > 0.001 {
        let filled = Rect::from_min_size(
            rect.min,
            Vec2::new((rect.width() * f).max(2.0), rect.height()),
        );
        painter.rect_filled(filled, radius, fill);
    }
}

/// Popover anclado a un rectángulo (posición calculada y limitada a la pantalla).
pub fn popover<R>(
    ui: &Ui,
    id: Id,
    anchor: Rect,
    width: f32,
    align_right: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let screen = ui.ctx().content_rect();
    let x = if align_right {
        anchor.right() - width
    } else {
        anchor.left()
    };
    let x = x.clamp(
        screen.left() + 12.0,
        (screen.right() - width - 12.0).max(screen.left() + 12.0),
    );
    let y = (anchor.bottom() + 6.0).min((screen.bottom() - 160.0).max(screen.top() + 12.0));
    // `default_size` define el tamaño máximo durante el primer pase de medida del Area;
    // sin él, egui limitaría el contenido al tamaño por defecto (600×400) y lo recortaría.
    let max_h = (screen.bottom() - y - 12.0).clamp(140.0, 640.0);
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(egui::pos2(x, y))
        .constrain_to(screen)
        .default_size([width, max_h])
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(theme::SURFACE_2)
                .stroke(Stroke::new(1.0, theme::LINE_STRONG))
                .corner_radius(theme::rounded(theme::R_LG))
                .inner_margin(Margin::same(6))
                .shadow(theme::shadow_popup())
                .show(ui, |ui| {
                    ui.set_width(width - 12.0);
                    add(ui)
                })
                .inner
        })
}

/// Popover que crece hacia arriba desde el ancla (para controles situados cerca del borde
/// inferior de la ventana, como el menú del reproductor).
pub fn popover_above<R>(
    ui: &Ui,
    id: Id,
    anchor: Rect,
    width: f32,
    align_right: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let screen = ui.ctx().content_rect();
    let (pivot, pos) = if align_right {
        let x = anchor
            .right()
            .clamp(screen.left() + width + 12.0, screen.right() - 12.0);
        (Align2::RIGHT_BOTTOM, egui::pos2(x, anchor.top() - 6.0))
    } else {
        let x = anchor.left().clamp(
            screen.left() + 12.0,
            (screen.right() - width - 12.0).max(screen.left() + 12.0),
        );
        (Align2::LEFT_BOTTOM, egui::pos2(x, anchor.top() - 6.0))
    };
    let max_h = (pos.y - screen.top() - 12.0).clamp(140.0, 700.0);
    egui::Area::new(id)
        .order(Order::Foreground)
        .pivot(pivot)
        .fixed_pos(pos)
        .constrain_to(screen)
        .default_size([width, max_h])
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(theme::SURFACE_2)
                .stroke(Stroke::new(1.0, theme::LINE_STRONG))
                .corner_radius(theme::rounded(theme::R_LG))
                .inner_margin(Margin::same(6))
                .shadow(theme::shadow_popup())
                .show(ui, |ui| {
                    ui.set_width(width - 12.0);
                    add(ui)
                })
                .inner
        })
}

/// "1 episodio" / "N episodios" (pluralización correcta).
pub fn episodes_count_label(n: i32) -> String {
    match n {
        1 => "1 episodio".to_string(),
        n => format!("{n} episodios"),
    }
}

/// Fila de menú dentro de un popover. Devuelve `true` si fue pulsada.
pub fn menu_item(ui: &mut Ui, label: &str, selected: bool, icon: Option<&str>) -> bool {
    let reduced = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(Id::unique("reduced_motion")))
        .unwrap_or(false);
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hov = hover_factor(ui, resp.id.with("mi"), resp.hovered(), reduced);
    let painter = ui.painter();
    if hov > 0.01 {
        painter.rect_filled(
            rect,
            theme::rounded(theme::R_SM),
            theme::with_alpha(theme::TEXT, 0.08 * hov),
        );
    }
    let fg = if selected {
        theme::TEXT
    } else {
        theme::mix(theme::TEXT_SECONDARY, theme::TEXT, hov)
    };
    let mut x = rect.left() + 10.0;
    if let Some(g) = icon {
        icons::paint(painter, g, egui::pos2(x + 8.0, rect.center().y), 15.0, fg);
        x += 24.0;
    }
    painter.text(
        egui::pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        if selected {
            typography::semibold(13.0)
        } else {
            typography::regular(13.5)
        },
        fg,
    );
    if selected {
        icons::paint(
            painter,
            icons::CHECK,
            egui::pos2(rect.right() - 14.0, rect.center().y),
            15.0,
            theme::ACCENT,
        );
    }
    resp.clicked()
}

/// Campo compacto de selección (etiqueta/valor + chevron). Devuelve su Response.
pub fn select_field(
    ui: &mut Ui,
    text: &str,
    active: bool,
    open: bool,
    min_width: f32,
    width_extra: f32,
) -> Response {
    let reduced = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(Id::unique("reduced_motion")))
        .unwrap_or(false);
    let font = if active {
        typography::medium(12.5)
    } else {
        typography::regular(12.5)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), theme::TEXT);
    let w = (galley.size().x + width_extra).max(min_width);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hov = hover_factor(ui, resp.id.with("sf-h"), resp.hovered() || open, reduced);
    let painter = ui.painter();
    let bg = theme::mix(
        theme::SURFACE_1,
        theme::SURFACE_2,
        hov.max(if active { 0.6 } else { 0.0 }),
    );
    painter.rect_filled(rect, theme::rounded(theme::R_MD), bg);
    let border = if open || active {
        theme::mix(theme::LINE, theme::LINE_STRONG, hov.max(0.6))
    } else {
        theme::mix(theme::LINE, theme::LINE_STRONG, hov)
    };
    painter.rect_stroke(
        rect,
        theme::rounded(theme::R_MD),
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    let fg = if active || open {
        theme::mix(theme::TEXT_SECONDARY, theme::TEXT, hov.max(0.5))
    } else {
        theme::mix(theme::TEXT_SECONDARY, theme::TEXT, hov)
    };
    let g = painter.layout_no_wrap(text.to_owned(), font, fg);
    let gh = g.size().y;
    painter.galley(
        egui::pos2(rect.left() + 12.0, rect.center().y - gh * 0.5),
        g,
        fg,
    );
    icons::paint(
        painter,
        if open {
            icons::CHEVRON_UP
        } else {
            icons::CHEVRON_DOWN
        },
        egui::pos2(rect.right() - 15.0, rect.center().y),
        14.0,
        fg,
    );
    resp
}

/// Control segmentado compacto (varias opciones excluyentes). Devuelve `true` si cambió.
pub fn segmented(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    options: &[&str],
    selected: &mut usize,
) -> bool {
    let reduced = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(Id::unique("reduced_motion")))
        .unwrap_or(false);
    let font = typography::medium(12.5);
    let mut widths = Vec::with_capacity(options.len());
    for opt in options {
        let galley = ui
            .painter()
            .layout_no_wrap((*opt).to_owned(), font.clone(), theme::TEXT);
        widths.push(galley.size().x + 22.0);
    }
    let base_id = ui.scope_id().with(id_salt);
    let total_w: f32 = widths.iter().sum::<f32>() + 4.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, 32.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, theme::rounded(theme::R_MD), theme::SURFACE_1);
    ui.painter().rect_stroke(
        rect,
        theme::rounded(theme::R_MD),
        Stroke::new(1.0, theme::LINE),
        egui::StrokeKind::Inside,
    );
    let mut changed = false;
    let mut x = rect.left() + 2.0;
    for (i, opt) in options.iter().enumerate() {
        let w = widths[i];
        let item_rect = Rect::from_min_size(
            egui::pos2(x, rect.top() + 2.0),
            Vec2::new(w, rect.height() - 4.0),
        );
        let id = base_id.with(i);
        let resp = ui
            .interact(item_rect, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let hov = hover_factor(ui, id.with("hov"), resp.hovered(), reduced);
        let is_sel = *selected == i;
        let painter = ui.painter();
        if is_sel {
            painter.rect_filled(item_rect, theme::rounded(theme::R_SM), theme::ACCENT_SOFT);
        } else if hov > 0.01 {
            painter.rect_filled(
                item_rect,
                theme::rounded(theme::R_SM),
                theme::with_alpha(theme::TEXT, 0.06 * hov),
            );
        }
        let color = if is_sel {
            theme::ACCENT_HOVER
        } else {
            theme::mix(theme::TEXT_SECONDARY, theme::TEXT, hov)
        };
        painter.text(
            item_rect.center(),
            Align2::CENTER_CENTER,
            *opt,
            if is_sel {
                typography::semibold(12.5)
            } else {
                font.clone()
            },
            color,
        );
        if resp.clicked() && !is_sel {
            *selected = i;
            changed = true;
        }
        x += w;
    }
    changed
}

/// Maqueta un texto con ancho máximo y como máximo `max_rows` líneas. Si no cabe, recorta
/// por límite de carácter (búsqueda binaria) y añade `…` al final de la última línea.
/// Devuelve `(galley, truncado)`.
pub fn clamped_text_galley(
    painter: &egui::Painter,
    text: &str,
    font: egui::FontId,
    color: Color32,
    width: f32,
    max_rows: usize,
) -> (std::sync::Arc<egui::Galley>, bool) {
    let make = |s: &str| {
        painter.layout_job(egui::text::LayoutJob::simple(
            s.to_owned(),
            font.clone(),
            color,
            width,
        ))
    };
    let full = make(text);
    if max_rows == 0 || full.rows.len() <= max_rows {
        return (full, false);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let mut cand: String = chars[..mid].iter().collect();
        cand.truncate(cand.trim_end().len());
        cand.push('…');
        let g = make(&cand);
        if g.rows.len() <= max_rows {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut out: String = chars[..lo].iter().collect();
    out.truncate(out.trim_end().len());
    out.push('…');
    (make(&out), true)
}

/// Texto con salto de línea limitado; devuelve el rect ocupado.
#[allow(clippy::too_many_arguments)]
pub fn wrapped_text(
    painter: &egui::Painter,
    text: &str,
    pos: egui::Pos2,
    font: egui::FontId,
    color: Color32,
    wrap_width: f32,
    max_rows: usize,
) -> Rect {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, wrap_width);
    if max_rows > 0 {
        job.wrap.max_rows = max_rows;
        job.wrap.overflow_character = Some('…');
    }
    let galley = painter.layout_job(job);
    let rect = Rect::from_min_size(pos, galley.size());
    painter.galley(pos, galley, color);
    rect
}

/// Texto con salto de línea limitado, **centrado horizontalmente** en `center_x` y con su
/// borde superior en `top`. Cada línea se centra respecto a `center_x` (a diferencia de
/// `wrapped_text`, que alinea a la izquierda). Devuelve el rect ocupado.
#[allow(clippy::too_many_arguments)]
pub fn wrapped_text_centered(
    painter: &egui::Painter,
    text: &str,
    center_x: f32,
    top: f32,
    font: egui::FontId,
    color: Color32,
    wrap_width: f32,
    max_rows: usize,
) -> Rect {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, wrap_width);
    job.halign = egui::Align::Center;
    if max_rows > 0 {
        job.wrap.max_rows = max_rows;
        job.wrap.overflow_character = Some('…');
    }
    let galley = painter.layout_job(job);
    // Con `halign = Center` las filas se disponen alrededor de x = 0: el punto de dibujo
    // debe ser directamente `center_x` (no `center_x - wrap_width / 2`).
    let pos = egui::pos2(center_x, top);
    let rect = Rect::from_min_size(
        egui::pos2(center_x - galley.size().x * 0.5, top),
        galley.size(),
    );
    painter.galley(pos, galley, color);
    rect
}

/// Formatea segundos como `m:ss` o `h:mm:ss`.
pub fn format_time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "0:00".to_string();
    }
    let total = seconds.floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formato_de_tiempo() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(65.4), "1:05");
        assert_eq!(format_time(3661.0), "1:01:01");
        assert_eq!(format_time(-5.0), "0:00");
        assert_eq!(format_time(f64::NAN), "0:00");
    }

    /// El placeholder y el icono del campo de búsqueda comparten el eje vertical del campo
    /// (centro exacto) y el texto no invade la zona del icono.
    #[test]
    fn campo_de_busqueda_centra_texto_e_icono() {
        let ctx = egui::Context::default();
        typography::install(&ctx);
        let mut value = String::new();
        let mut out_shapes = Vec::new();
        for pass in 0..4 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(800.0, 300.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ =
                        search_field(ui, "probe", &mut value, "Buscar anime…", 560.0, 44.0, false);
                },
            );
            output.textures_delta.clear();
            if pass == 3 {
                out_shapes = output.shapes;
            }
        }
        let mut field: Option<Rect> = None;
        let mut icon_ink: Option<Rect> = None;
        let mut hint: Option<(Rect, Rect)> = None;
        for cs in &out_shapes {
            match &cs.shape {
                egui::Shape::Rect(r) if r.fill == theme::SURFACE_1 => field = Some(r.rect),
                egui::Shape::Text(t) => {
                    let ink = t.galley.mesh_bounds.translate(t.pos.to_vec2());
                    if t.galley.text() == icons::SEARCH {
                        icon_ink = Some(ink);
                    } else if t.galley.text().starts_with("Buscar") {
                        hint = Some((Rect::from_min_size(t.pos, t.galley.size()), ink));
                    }
                }
                _ => {}
            }
        }
        let field = field.expect("fondo del campo de búsqueda");
        let icon_ink = icon_ink.expect("icono de búsqueda");
        let (hint_row, hint_ink) = hint.expect("placeholder del campo de búsqueda");
        assert!(
            (icon_ink.center().y - field.center().y).abs() < 0.6,
            "icono descentrado verticalmente: tinta {:?} frente al centro {:?}",
            icon_ink.center(),
            field.center()
        );
        assert!(
            (icon_ink.center().x - (field.left() + 22.0)).abs() < 0.6,
            "icono desplazado horizontalmente: tinta {:?}",
            icon_ink.center()
        );
        assert!(
            (hint_row.center().y - field.center().y).abs() < 0.75,
            "placeholder descentrado: fila {:?} frente al centro {:?}",
            hint_row.center(),
            field.center()
        );
        assert!(
            (hint_ink.center().y - field.center().y).abs() < 1.5,
            "tinta del placeholder descentrada: {:?} frente a {:?}",
            hint_ink.center(),
            field.center()
        );
        assert!(
            hint_row.left() >= field.left() + 42.0 - 0.5,
            "el texto invade la zona del icono"
        );
    }

    /// `wrapped_text_centered` centra cada línea respecto a `center_x`, tanto si cabe en
    /// una línea como si se parte en varias.
    #[test]
    fn texto_envuelto_centrado() {
        let ctx = egui::Context::default();
        typography::install(&ctx);
        let center_x = 300.0;
        let cases = [
            "Guarda animes desde su ficha y los encontrarás aquí.",
            "Durante su búsqueda de una década para derrotar al Rey Demonio, los miembros del grupo del héroe-forjan lazos de amistad y recuerdos imborrables que los acompañarán para siempre.",
        ];
        for text in cases {
            let mut out_shapes = Vec::new();
            for pass in 0..3 {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::new(600.0, 400.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        let _ = wrapped_text_centered(
                            ui.painter(),
                            text,
                            center_x,
                            40.0,
                            typography::regular(13.5),
                            theme::TEXT_SECONDARY,
                            420.0,
                            3,
                        );
                    },
                );
                output.textures_delta.clear();
                if pass == 2 {
                    out_shapes = output.shapes;
                }
            }
            let mut found = false;
            for cs in &out_shapes {
                if let egui::Shape::Text(t) = &cs.shape {
                    if t.galley.text() == text {
                        found = true;
                        let ink = t.galley.mesh_bounds.translate(t.pos.to_vec2());
                        assert!(
                            (ink.center().x - center_x).abs() < 0.75,
                            "texto descentrado: tinta {:?} frente a center_x {center_x}",
                            ink.center()
                        );
                    }
                }
            }
            assert!(found, "no se encontró el texto dibujado");
        }
    }

    /// Un clic simple sobre el slider (sin arrastrar) actualiza el valor al punto pulsado y
    /// marca `response.clicked()`, que es lo que usa la barra de progreso para hacer `seek`.
    #[test]
    fn slider_responde_a_un_clic_simple() {
        let ctx = egui::Context::default();
        typography::install(&ctx);
        let rect = Rect::from_min_size(egui::pos2(200.0, 100.0), Vec2::new(400.0, 22.0));
        let mut value = 0.0_f64;
        let clicked = std::cell::Cell::new(false);
        let changed = std::cell::Cell::new(false);
        let press = |pressed: bool| egui::Event::PointerButton {
            pos: egui::pos2(400.0, 111.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        let frames: Vec<(f64, Vec<egui::Event>)> = vec![
            (0.0, vec![]),
            (0.05, vec![]),
            (
                0.10,
                vec![egui::Event::PointerMoved(egui::pos2(400.0, 111.0))],
            ),
            (0.20, vec![press(true)]),
            (0.30, vec![press(false)]),
            (0.40, vec![]),
        ];
        for (t, evs) in frames {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(1000.0, 400.0),
                    )),
                    time: Some(t),
                    events: evs,
                    ..Default::default()
                },
                |ui| {
                    let resp = slider_in_rect(
                        ui,
                        Id::unique("t_slider"),
                        &mut value,
                        0.0,
                        100.0,
                        rect,
                        SliderStyle::progress(),
                    );
                    if resp.response.clicked() {
                        clicked.set(true);
                    }
                    if resp.changed {
                        changed.set(true);
                    }
                },
            );
            output.textures_delta.clear();
        }
        assert!(clicked.get(), "el slider no recibió el clic");
        assert!(changed.get(), "el slider no marcó el cambio");
        assert!(
            (value - 50.0).abs() < 0.01,
            "valor tras el clic en el 50 %: {value}"
        );
    }
}
