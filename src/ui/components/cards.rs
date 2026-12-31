//! Tarjetas de contenido (portadas verticales, miniaturas horizontales) con zoom sutil
//! al pasar el cursor. La geometría no cambia en hover: solo la imagen y el color del texto.

use crate::core::events::EventBus;
use crate::providers::ProviderHub;
use crate::services::images::ImageManager;
use crate::ui::animations::hover_factor;
use crate::ui::{components, theme, typography as ty};
use egui::{Color32, CursorIcon, Response, Sense, Stroke, Ui, Vec2};

pub struct CardEnv<'a> {
    pub images: &'a mut ImageManager,
    pub providers: &'a ProviderHub,
    pub bus: &'a EventBus,
    pub reduced_motion: bool,
    pub now: f64,
}

impl CardEnv<'_> {
    pub fn paint_image(
        &mut self,
        ui: &mut Ui,
        url: &str,
        rect: egui::Rect,
        radius: u8,
        opacity: f32,
    ) -> egui::Response {
        self.images
            .paint(ui, self.providers, self.bus, url, rect, radius, opacity)
    }
}

/// Tarjeta de portada vertical 2:3 con título (máx. 2 líneas) y línea secundaria.
/// Devuelve el `Response` de toda la tarjeta (clic → abrir ficha).
pub fn poster_card(
    ui: &mut Ui,
    env: &mut CardEnv,
    title: &str,
    cover: &str,
    meta: &str,
    width: f32,
) -> Response {
    let poster_h = (width * 1.5).round();
    let title_h = 40.0;
    let meta_h = 18.0;
    let gap_after_poster = 10.0;
    let card_h = poster_h + gap_after_poster + title_h + meta_h;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, card_h), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = hover_factor(ui, resp.id.with("pc-h"), resp.hovered(), env.reduced_motion);
    let poster = egui::Rect::from_min_size(rect.min, Vec2::new(width, poster_h));

    // Fondo del póster (marcador) y sombra muy sutil que crece con el hover.
    if hover > 0.01 {
        let shadow_rect = poster.translate(Vec2::new(0.0, 6.0 * hover));
        ui.painter().rect_filled(
            shadow_rect.expand(2.0),
            theme::rounded(theme::R_LG),
            Color32::from_black_alpha((70.0 * hover) as u8),
        );
    }
    let zoom = 1.0 + 0.03 * hover;
    let scaled = egui::Rect::from_center_size(poster.center(), poster.size() * zoom);
    env.images
        .paint(ui, env.providers, env.bus, cover, scaled, theme::R_LG, 1.0);

    // Borde de foco para navegación con teclado.
    if resp.has_focus() {
        ui.painter().rect_stroke(
            poster.expand(2.0),
            theme::rounded(theme::R_LG + 1),
            Stroke::new(1.5, theme::ACCENT),
            egui::StrokeKind::Outside,
        );
    }

    // Título (2 líneas máximo).
    let title_color = theme::mix(theme::TEXT, Color32::WHITE, hover * 0.6);
    let mut job =
        egui::text::LayoutJob::simple(title.to_owned(), ty::medium(14.0), title_color, width);
    job.wrap.max_rows = 2;
    job.wrap.overflow_character = Some('…');
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        egui::pos2(poster.left(), poster.bottom() + gap_after_poster),
        galley,
        title_color,
    );

    // Línea secundaria (tipo, año...).
    if !meta.is_empty() {
        ui.painter().text(
            egui::pos2(
                poster.left(),
                poster.bottom() + gap_after_poster + title_h + 2.0,
            ),
            egui::Align2::LEFT_CENTER,
            meta,
            ty::regular(12.0),
            theme::TEXT_MUTED,
        );
    }
    resp
}

/// Tarjeta horizontal (miniaturas de episodios): imagen 3:2 + título + subtítulo.
/// `progress` pinta una barra fina de progreso en la base de la miniatura.
#[allow(clippy::too_many_arguments)]
pub fn wide_card(
    ui: &mut Ui,
    env: &mut CardEnv,
    title: &str,
    subtitle: &str,
    image_url: &str,
    width: f32,
    aspect: f32,
    progress: Option<f32>,
    overlay_play: bool,
) -> Response {
    let img_h = (width / aspect).round();
    let title_h = 38.0;
    let sub_h = 18.0;
    let gap = 10.0;
    let card_h = img_h + gap + title_h + sub_h;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, card_h), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = hover_factor(ui, resp.id.with("wc-h"), resp.hovered(), env.reduced_motion);
    let poster = egui::Rect::from_min_size(rect.min, Vec2::new(width, img_h));

    if hover > 0.01 {
        ui.painter().rect_filled(
            poster.translate(Vec2::new(0.0, 6.0 * hover)).expand(2.0),
            theme::rounded(theme::R_LG),
            Color32::from_black_alpha((70.0 * hover) as u8),
        );
    }
    let zoom = 1.0 + 0.03 * hover;
    let scaled = egui::Rect::from_center_size(poster.center(), poster.size() * zoom);
    env.images.paint(
        ui,
        env.providers,
        env.bus,
        image_url,
        scaled,
        theme::R_LG,
        1.0,
    );

    // Barra de progreso fina sobre la miniatura (si hay progreso real guardado).
    if let Some(p) = progress {
        let track = egui::Rect::from_min_size(
            egui::pos2(poster.left() + 10.0, poster.bottom() - 10.0),
            Vec2::new(poster.width() - 20.0, 3.0),
        );
        components::progress_bar(
            ui.painter(),
            track,
            p.clamp(0.0, 1.0),
            theme::with_alpha(Color32::WHITE, 0.28),
            theme::ACCENT,
        );
    }
    if overlay_play && hover > 0.01 {
        let c = poster.center();
        ui.painter()
            .circle_filled(c, 23.0, Color32::from_black_alpha((120.0 * hover) as u8));
        ui.painter().circle_stroke(
            c,
            23.0,
            Stroke::new(1.0, theme::with_alpha(theme::TEXT, 0.6 * hover)),
        );
        // `icons::paint` centra ópticamente la tinta del triángulo sobre el centro exacto de
        // la miniatura (no sobre la tarjeta completa ni sobre el icono lógico).
        crate::ui::icons::paint(
            ui.painter(),
            crate::ui::icons::PLAY,
            c,
            20.0,
            theme::with_alpha(Color32::WHITE, hover),
        );
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            poster.expand(2.0),
            theme::rounded(theme::R_LG + 1),
            Stroke::new(1.5, theme::ACCENT),
            egui::StrokeKind::Outside,
        );
    }

    let title_color = theme::mix(theme::TEXT, Color32::WHITE, hover * 0.6);
    let mut job =
        egui::text::LayoutJob::simple(title.to_owned(), ty::medium(14.0), title_color, width);
    job.wrap.max_rows = 2;
    job.wrap.overflow_character = Some('…');
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        egui::pos2(poster.left(), poster.bottom() + gap),
        galley,
        title_color,
    );
    if !subtitle.is_empty() {
        ui.painter().text(
            egui::pos2(poster.left(), poster.bottom() + gap + title_h + 2.0),
            egui::Align2::LEFT_CENTER,
            subtitle,
            ty::regular(12.5),
            theme::TEXT_SECONDARY,
        );
    }
    resp
}

/// Altura total de una tarjeta ancha (para reservar espacio en filas).
pub fn wide_card_height(width: f32, aspect: f32) -> f32 {
    (width / aspect).round() + 10.0 + 38.0 + 18.0
}
