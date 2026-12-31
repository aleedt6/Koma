//! Reproductor nativo a pantalla completa de la ventana: vídeo libmpv (OpenGL) con
//! controles propios superpuestos, AniSkip, rueda de volumen, transición al siguiente
//! episodio y OSD temporales.

use crate::app::{update_volume_osd, App, PlayerMenu, PlayerOsd};
use crate::models::Embed;
use crate::player::playback::PlaybackState;
use crate::ui::animations::{self, hover_factor, Easing};
use crate::ui::components::{
    self, format_time, icon_button, menu_item, progress_bar, round_icon_button, segmented,
    slider_in_rect, Button, SliderStyle,
};
use crate::ui::{icons, paint, theme, typography as ty};
use egui::{Align, Align2, Color32, CursorIcon, Id, Layout, Pos2, Rect, Sense, Stroke, Ui, Vec2};

const CONTROLS_HIDE_SECS: f64 = 2.5;
const VOLUME_OSD_HOLD_SECS: f64 = 1.0;
const HINT_OSD_SECS: f64 = 1.25;
const OSD_FADE_IN: f64 = 0.12;
const OSD_FADE_OUT: f64 = 0.20;
const WHEEL_STEP_PERCENT: f64 = 5.0;
const WHEEL_POINTS_PER_STEP: f32 = 40.0;
const FLOATING_MARGIN: f32 = 28.0;
const BOTTOM_BAR_HEIGHT: f32 = 124.0;
const NEXT_CARD_WIDTH: f32 = 300.0;
const NEXT_CARD_HEIGHT: f32 = 120.0;
const SKIP_BUTTON_HEIGHT: f32 = 40.0;
const FLOATING_GAP: f32 = 12.0;

/// Ajusta un rectángulo de aspecto `aspect` dentro de `outer` (letterbox centrado).
pub fn fit_rect(outer: Rect, aspect: f32) -> Rect {
    let aspect = if aspect.is_finite() && aspect > 0.05 {
        aspect
    } else {
        16.0 / 9.0
    };
    let outer_aspect = outer.width() / outer.height().max(1.0);
    if outer_aspect > aspect {
        let h = outer.height();
        let w = (h * aspect).round().min(outer.width());
        Rect::from_center_size(outer.center(), Vec2::new(w, h))
    } else {
        let w = outer.width();
        let h = (w / aspect).round().min(outer.height());
        Rect::from_center_size(outer.center(), Vec2::new(w, h))
    }
}

/// Aviso breve con icono: reemplaza cualquier OSD anterior y no altera la visibilidad de
/// los controles (no modifica `last_activity`).
macro_rules! show_hint {
    ($player:expr, $icon:expr, $text:expr, $now:expr) => {{
        $player.osd = Some(PlayerOsd::Hint {
            icon: $icon,
            text: $text.into(),
            started: $now,
        });
    }};
}

/// Icono de volumen coherente con el nivel y el estado de silencio.
fn volume_icon(volume: f64, muted: bool) -> &'static str {
    if muted || volume <= 0.5 {
        icons::VOLUME_X
    } else if volume < 50.0 {
        icons::VOLUME_1
    } else {
        icons::VOLUME_2
    }
}

fn ease_out(t: f32) -> f32 {
    Easing::EaseOut.apply(t.clamp(0.0, 1.0))
}

/// Convierte el desplazamiento de la rueda del ratón en pasos enteros de volumen (cada paso
/// son 5 puntos porcentuales). Las muescas tradicionales (`Line`, 1.0 por muesca) producen
/// exactamente un paso cada una; los dispositivos de alta precisión (`Point`) acumulan hasta
/// completar 40 puntos por paso. Una sola muesca nunca multiplica el incremento.
pub fn wheel_volume_steps(
    line_delta: f32,
    point_delta: f32,
    line_accum: &mut f32,
    point_accum: &mut f32,
) -> i32 {
    *line_accum += line_delta;
    *point_accum += point_delta;
    let mut steps: i32 = 0;
    while line_accum.abs() >= 0.99 {
        steps += line_accum.signum() as i32;
        *line_accum -= line_accum.signum();
    }
    while point_accum.abs() >= WHEEL_POINTS_PER_STEP {
        steps += point_accum.signum() as i32;
        *point_accum -= point_accum.signum() * WHEEL_POINTS_PER_STEP;
    }
    steps
}

/// Acción devuelta por el componente "Siguiente episodio".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NextCardAction {
    PlayNow,
    Cancel,
}

impl App {
    pub fn view_player(&mut self, ui: &mut Ui) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::BLACK).inner_margin(0))
            .show(ui, |ui| {
                self.player_ui(ui);
            });
    }

    fn player_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let reduced = self.cfg.reduced_motion;
        let window = ui.max_rect();
        ui.painter().rect_filled(window, 0, Color32::BLACK);

        let Some(engine) = self.engine.clone() else {
            let msg = self
                .engine_error
                .clone()
                .unwrap_or_else(|| "libmpv no está disponible.".into());
            self.player_error_screen(ui, window, &msg);
            return;
        };
        if self.player.is_none() {
            return;
        }
        let engine_ok = engine.mpv().is_some();
        let is_fullscreen = self.fullscreen;

        let mut act_exit = false;
        let mut act_fullscreen = false;
        let mut act_next = false;
        let mut act_prev = false;
        let mut act_retry = false;
        let mut act_switch: Option<Embed> = None;
        let mut act_skip_now = false;
        let mut act_cancel_autoplay = false;

        {
            let Some(player) = self.player.as_mut() else {
                return;
            };
            let session = &mut player.session;
            let cfg = &self.cfg;

            // ------------------------------------------------ actividad del usuario
            let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
            // Ruido, F12 y las teclas que solo muestran un OSD (volumen, subtítulos, salto)
            // no cuentan como actividad que revele los controles.
            let had_input = ctx.input(|i| {
                i.pointer.delta() != Vec2::ZERO
                    || i.events.iter().any(|e| {
                        !matches!(
                            e,
                            egui::Event::PointerMoved(_)
                                | egui::Event::MouseWheel { .. }
                                | egui::Event::WindowFocused(_)
                                | egui::Event::Key {
                                    key: egui::Key::F12,
                                    ..
                                }
                                | egui::Event::Key {
                                    key: egui::Key::M,
                                    ..
                                }
                                | egui::Event::Key {
                                    key: egui::Key::ArrowUp,
                                    ..
                                }
                                | egui::Event::Key {
                                    key: egui::Key::ArrowDown,
                                    ..
                                }
                                | egui::Event::Key {
                                    key: egui::Key::C,
                                    ..
                                }
                                | egui::Event::Key {
                                    key: egui::Key::S,
                                    ..
                                }
                        )
                    })
            });
            let pointer_over_controls = pointer_pos
                .map(|p| {
                    player.top_rect.map(|r| r.contains(p)).unwrap_or(false)
                        || player.bottom_rect.map(|r| r.contains(p)).unwrap_or(false)
                })
                .unwrap_or(false);
            player.pointer_on_controls = pointer_over_controls;
            if had_input {
                player.last_activity = now;
            }

            let ready_now = matches!(
                session.state,
                PlaybackState::Playing | PlaybackState::Paused
            );

            // ------------------------------------------------ rueda del ratón → volumen
            // No se captura cuando hay un menú/selector/panel abierto.
            if player.menu.is_none() && ready_now {
                let (mut line, mut point) = (0.0f32, 0.0f32);
                ctx.input(|i| {
                    for e in &i.events {
                        if let egui::Event::MouseWheel { unit, delta, .. } = e {
                            match unit {
                                egui::MouseWheelUnit::Line => line += delta.y,
                                egui::MouseWheelUnit::Point => point += delta.y,
                                egui::MouseWheelUnit::Page => line += delta.y * 3.0,
                            }
                        }
                    }
                });
                if line != 0.0 || point != 0.0 {
                    let steps = wheel_volume_steps(
                        line,
                        point,
                        &mut player.wheel_line_accum,
                        &mut player.wheel_point_accum,
                    );
                    if steps != 0 {
                        let target =
                            (session.volume + steps as f64 * WHEEL_STEP_PERCENT).clamp(0.0, 100.0);
                        if (target - session.volume).abs() > 0.001 {
                            session.set_volume(target);
                            update_volume_osd(
                                &mut player.osd,
                                &mut player.last_volume_level,
                                session.volume as f32,
                                session.muted,
                                now,
                                reduced,
                            );
                        }
                    }
                }
            } else if !ready_now {
                player.wheel_line_accum = 0.0;
                player.wheel_point_accum = 0.0;
            }

            // ------------------------------------------------ clic simple pendiente
            if let Some(t) = player.pending_click_at {
                if now >= t {
                    if player.menu.is_some() {
                        player.menu = None;
                    } else {
                        let _ = session.toggle_pause();
                    }
                    player.pending_click_at = None;
                    player.last_activity = now;
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                        (t - now).max(0.01),
                    ));
                }
            }

            // ------------------------------------------------ teclado
            let typing = ctx.memory(|m| m.focused()).is_some();
            if !typing {
                let key = |k: egui::Key| ctx.input(|i| i.key_pressed(k));
                if key(egui::Key::Escape) {
                    if player.menu.is_some() {
                        player.menu = None;
                    } else if is_fullscreen {
                        act_fullscreen = true;
                    }
                    player.last_activity = now;
                }
                if key(egui::Key::Space) {
                    let _ = session.toggle_pause();
                    player.last_activity = now;
                }
                if key(egui::Key::F) {
                    act_fullscreen = true;
                }
                if key(egui::Key::M) {
                    session.toggle_mute();
                    update_volume_osd(
                        &mut player.osd,
                        &mut player.last_volume_level,
                        session.volume as f32,
                        session.muted,
                        now,
                        reduced,
                    );
                }
                if key(egui::Key::ArrowRight) {
                    session.seek_relative(5.0);
                    show_hint!(player, Some(icons::SKIP_FORWARD), "+5 s", now);
                    player.last_activity = now;
                }
                if key(egui::Key::ArrowLeft) {
                    session.seek_relative(-5.0);
                    show_hint!(player, Some(icons::SKIP_BACK), "−5 s", now);
                    player.last_activity = now;
                }
                if key(egui::Key::ArrowUp) {
                    session.set_volume((session.volume + 5.0).clamp(0.0, 100.0));
                    update_volume_osd(
                        &mut player.osd,
                        &mut player.last_volume_level,
                        session.volume as f32,
                        session.muted,
                        now,
                        reduced,
                    );
                }
                if key(egui::Key::ArrowDown) {
                    session.set_volume((session.volume - 5.0).clamp(0.0, 100.0));
                    update_volume_osd(
                        &mut player.osd,
                        &mut player.last_volume_level,
                        session.volume as f32,
                        session.muted,
                        now,
                        reduced,
                    );
                }
                if key(egui::Key::N) {
                    act_next = true;
                }
                if key(egui::Key::P) {
                    act_prev = true;
                }
                if key(egui::Key::C) {
                    if session.has_subtitles() {
                        session.toggle_subtitles();
                        let on = session.subtitle_tracks.iter().any(|t| t.selected);
                        show_hint!(
                            player,
                            Some(icons::CAPTIONS),
                            if on {
                                "Subtítulos activados"
                            } else {
                                "Subtítulos desactivados"
                            },
                            now
                        );
                    } else {
                        show_hint!(
                            player,
                            Some(icons::CAPTIONS),
                            "Sin subtítulos disponibles",
                            now
                        );
                    }
                }
                if key(egui::Key::S) {
                    if let Some(kind) = session.skip_active() {
                        show_hint!(player, Some(icons::SKIP_FORWARD), kind.skipped_label(), now);
                    }
                }
            }

            // ------------------------------------------------ geometría del vídeo
            let aspect = if session.has_video {
                session.video_aspect
            } else {
                16.0 / 9.0
            };
            let video_rect = fit_rect(window, aspect);
            if engine_ok {
                // El callback se registra siempre para que el contexto de render de mpv se
                // cree en el primer frame; solo compone imagen cuando ya hay vídeo.
                engine.set_video_active(session.has_video);
                let cb = engine.make_paint_callback(video_rect);
                ui.painter().add(cb);
            }

            // ------------------------------------------------ estado visual
            let state = session.state.clone();
            let ready = ready_now;
            let current_ep = session.ctx.episode;
            let pos_in_list = player.episode_numbers.iter().position(|n| *n == current_ep);
            let prev_exists = pos_in_list.map(|i| i > 0).unwrap_or(false);
            let next_exists = pos_in_list
                .map(|i| i + 1 < player.episode_numbers.len())
                .unwrap_or(false);
            let next_episode = pos_in_list.and_then(|i| player.episode_numbers.get(i + 1).copied());

            // Visibilidad de controles: 2,5 s de inactividad; siempre visibles si está en pausa,
            // hay un menú abierto, se arrastra la barra o el puntero está sobre ellos.
            let keep_visible = player.pointer_on_controls
                || player.menu.is_some()
                || player.seek_drag.is_some()
                || !matches!(state, PlaybackState::Playing);
            let visible = keep_visible || (now - player.last_activity) < CONTROLS_HIDE_SECS;
            player.controls.animate_to(
                if visible { 1.0 } else { 0.0 },
                now,
                animations::D_CONTROLS,
                Easing::EaseOut,
                reduced,
            );
            let ctrl = player.controls.update(now);
            if player.controls.is_animating() {
                ctx.request_repaint();
            }
            let top_alpha = if ready { ctrl } else { 1.0 };
            let show_top = top_alpha > 0.02;
            let show_bottom = ready && ctrl > 0.02;

            // ------------------------------------------------ interacción con el vídeo
            let mut top_rect = Rect::NOTHING;
            let mut bottom_rect = Rect::NOTHING;
            if ready {
                let vresp =
                    ui.interact(video_rect, Id::unique("player_video_click"), Sense::click());
                let over_chrome = pointer_over_controls
                    || player
                        .menu_anchor
                        .map(|r| pointer_pos.map(|p| r.contains(p)).unwrap_or(false))
                        .unwrap_or(false);
                if !over_chrome {
                    if vresp.double_clicked() {
                        player.pending_click_at = None;
                        act_fullscreen = true;
                    } else if vresp.clicked() {
                        if player.menu.is_some() {
                            player.menu = None;
                        } else {
                            player.pending_click_at = Some(now + 0.2);
                            ctx.request_repaint_after(std::time::Duration::from_millis(205));
                        }
                    }
                }
            }

            // ------------------------------------------------ overlays de estado
            match &state {
                PlaybackState::Resolving => {
                    let c = video_rect.center();
                    let p = ui.painter();
                    paint::spinner(p, c - Vec2::new(0.0, 14.0), 16.0, now, theme::ACCENT, 2.6);
                    p.text(
                        c + Vec2::new(0.0, 24.0),
                        Align2::CENTER_CENTER,
                        "Buscando un servidor disponible…",
                        ty::medium(15.0),
                        theme::TEXT,
                    );
                    p.text(
                        c + Vec2::new(0.0, 48.0),
                        Align2::CENTER_CENTER,
                        format!("Episodio {}", session.ctx.episode),
                        ty::regular(12.5),
                        theme::TEXT_SECONDARY,
                    );
                    ctx.request_repaint_after(std::time::Duration::from_millis(60));
                }
                PlaybackState::Loading => {
                    let c = window.center();
                    let p = ui.painter();
                    paint::spinner(p, c - Vec2::new(0.0, 16.0), 16.0, now, theme::ACCENT, 2.6);
                    p.text(
                        c + Vec2::new(0.0, 22.0),
                        Align2::CENTER_CENTER,
                        "Cargando episodio…",
                        ty::medium(15.0),
                        theme::TEXT,
                    );
                    if let Some(e) = &session.current_embed {
                        p.text(
                            c + Vec2::new(0.0, 46.0),
                            Align2::CENTER_CENTER,
                            format!("{} · {}", e.name, e.audio),
                            ty::regular(12.5),
                            theme::TEXT_SECONDARY,
                        );
                    }
                    ctx.request_repaint_after(std::time::Duration::from_millis(60));
                }
                PlaybackState::Error(msg) => {
                    ui.painter()
                        .rect_filled(window, 0, Color32::from_black_alpha(150));
                    let msg = msg.clone();
                    let has_alt = session.all_candidates.len() > 1;
                    let box_rect = Rect::from_center_size(
                        window.center(),
                        Vec2::new((window.width() - 48.0).min(620.0), 330.0),
                    );
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(box_rect)
                            .layout(Layout::top_down(Align::Center)),
                        |ui| {
                            ui.add_space(8.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(44.0, 44.0),
                                Layout::centered_and_justified(egui::Direction::TopDown),
                                |ui| {
                                    icons::paint_in(
                                        ui.painter(),
                                        icons::CIRCLE_ALERT,
                                        ui.max_rect(),
                                        34.0,
                                        theme::DANGER,
                                    );
                                },
                            );
                            ui.add_space(10.0);
                            ui.label(
                                egui::RichText::new("No se pudo reproducir el episodio")
                                    .font(ty::display_bold(22.0))
                                    .color(theme::TEXT),
                            );
                            ui.add_space(8.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(540.0_f32.min(box_rect.width()), 96.0),
                                Layout::top_down(Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&msg)
                                                .font(ty::regular(13.5))
                                                .color(theme::TEXT_SECONDARY),
                                        )
                                        .wrap(),
                                    );
                                },
                            );
                            ui.add_space(14.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                if Button::primary("Reintentar")
                                    .icon(icons::REFRESH_CW)
                                    .height(40.0)
                                    .show(ui)
                                    .clicked()
                                {
                                    act_retry = true;
                                }
                                if has_alt {
                                    let alt = Button::secondary("Elegir servidor")
                                        .icon(icons::SLIDERS)
                                        .height(40.0)
                                        .show(ui);
                                    if alt.clicked() {
                                        player.menu = Some(PlayerMenu::Settings);
                                        player.menu_anchor = Some(alt.rect);
                                    }
                                }
                                if Button::secondary("Volver")
                                    .icon(icons::ARROW_LEFT)
                                    .height(40.0)
                                    .show(ui)
                                    .clicked()
                                {
                                    act_exit = true;
                                }
                            });
                        },
                    );
                }
                PlaybackState::Ended => {
                    ui.painter()
                        .rect_filled(window, 0, Color32::from_black_alpha(120));
                    let box_rect = Rect::from_center_size(
                        window.center(),
                        Vec2::new((window.width() - 48.0).min(600.0), 250.0),
                    );
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(box_rect)
                            .layout(Layout::top_down(Align::Center)),
                        |ui| {
                            ui.add_space(16.0);
                            ui.label(
                                egui::RichText::new("Fin del episodio")
                                    .font(ty::display_bold(24.0))
                                    .color(theme::TEXT),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(format!(
                                    "{}  ·  Episodio {}",
                                    session.ctx.title, session.ctx.episode
                                ))
                                .font(ty::regular(13.5))
                                .color(theme::TEXT_SECONDARY),
                            );
                            ui.add_space(22.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                if next_exists {
                                    if Button::primary("Siguiente episodio")
                                        .icon(icons::SKIP_FORWARD)
                                        .height(42.0)
                                        .show(ui)
                                        .clicked()
                                    {
                                        act_next = true;
                                    }
                                    if Button::secondary("Volver a ver")
                                        .icon(icons::ROTATE_CCW)
                                        .height(42.0)
                                        .show(ui)
                                        .clicked()
                                    {
                                        session.replay();
                                        player.last_activity = now;
                                    }
                                    if Button::secondary("Volver")
                                        .icon(icons::ARROW_LEFT)
                                        .height(42.0)
                                        .show(ui)
                                        .clicked()
                                    {
                                        act_exit = true;
                                    }
                                } else {
                                    // Sin siguiente episodio: se ofrece volver a la ficha.
                                    if Button::primary("Volver a la ficha")
                                        .icon(icons::ARROW_LEFT)
                                        .height(42.0)
                                        .show(ui)
                                        .clicked()
                                    {
                                        act_exit = true;
                                    }
                                    if Button::secondary("Volver a ver")
                                        .icon(icons::ROTATE_CCW)
                                        .height(42.0)
                                        .show(ui)
                                        .clicked()
                                    {
                                        session.replay();
                                        player.last_activity = now;
                                    }
                                }
                            });
                        },
                    );
                }
                PlaybackState::Playing | PlaybackState::Paused => {
                    if session.buffering && session.has_video {
                        let c = window.center();
                        let p = ui.painter();
                        p.circle_filled(c, 34.0, Color32::from_black_alpha(150));
                        paint::spinner(p, c, 14.0, now, theme::TEXT, 2.4);
                        ctx.request_repaint_after(std::time::Duration::from_millis(60));
                    }
                }
            }

            // ------------------------------------------------ barra superior
            if show_top {
                let h = 96.0_f32.min(window.height() * 0.25);
                let bar = Rect::from_min_size(window.min, Vec2::new(window.width(), h));
                // Degradado de protección calculado para que el título y el subtítulo
                // mantengan contraste ≥ 4.5:1 incluso sobre fotogramas completamente blancos.
                paint::gradient_rect(
                    ui.painter(),
                    bar,
                    false,
                    &[
                        (0.0, Color32::from_black_alpha((235.0 * top_alpha) as u8)),
                        (0.62, Color32::from_black_alpha((190.0 * top_alpha) as u8)),
                        (1.0, Color32::from_black_alpha(0)),
                    ],
                );
                top_rect = Rect::from_min_size(window.min, Vec2::new(window.width(), 72.0));
                let content = Rect::from_min_size(
                    window.min + Vec2::new(20.0, 12.0),
                    Vec2::new((window.width() - 40.0).max(100.0), 48.0),
                );
                let top_interactive = !ready || ctrl > 0.35;
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(content)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.set_opacity(top_alpha);
                        if top_interactive {
                            if round_icon_button(
                                ui,
                                icons::ARROW_LEFT,
                                40.0,
                                18.0,
                                false,
                                Some("Volver"),
                            )
                            .clicked()
                            {
                                act_exit = true;
                            }
                        } else {
                            ui.add_space(40.0);
                        }
                        ui.add_space(12.0);
                        let max_text_w = (window.width() * 0.56).max(220.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(max_text_w, 44.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.add_space(1.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&session.ctx.title)
                                            .font(ty::semibold(15.5))
                                            .color(theme::TEXT),
                                    )
                                    .truncate(),
                                );
                                let mut sub = format!(
                                    "Episodio {} de {}",
                                    session.ctx.episode,
                                    session.ctx.episode_count.max(session.ctx.episode)
                                );
                                if let Some(t) = &session.ctx.episode_title {
                                    sub.push_str("  ·  ");
                                    sub.push_str(t);
                                }
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(sub)
                                            .font(ty::regular(12.5))
                                            .color(theme::TEXT_ON_MEDIA_SECONDARY),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                    },
                );
            }

            // ------------------------------------------------ barra inferior
            if show_bottom {
                let bar_h = BOTTOM_BAR_HEIGHT.min(window.height() * 0.4);
                let bar = Rect::from_min_size(
                    Pos2::new(window.left(), window.bottom() - bar_h),
                    Vec2::new(window.width(), bar_h),
                );
                // Protección inferior: la zona de tiempos y botones (últimos ~55 px) queda
                // siempre por encima de ~185 de alfa para garantizar legibilidad sobre vídeo claro.
                paint::gradient_rect(
                    ui.painter(),
                    bar,
                    false,
                    &[
                        (0.0, Color32::from_black_alpha(0)),
                        (0.35, Color32::from_black_alpha((95.0 * ctrl) as u8)),
                        (0.68, Color32::from_black_alpha((185.0 * ctrl) as u8)),
                        (1.0, Color32::from_black_alpha((235.0 * ctrl) as u8)),
                    ],
                );
                bottom_rect = bar;
                let bottom_interactive = ctrl > 0.35;
                let pad = 28.0_f32.max(window.width() * 0.018);
                let content = Rect::from_min_size(
                    Pos2::new(window.left() + pad, window.bottom() - 96.0),
                    Vec2::new((window.width() - 2.0 * pad).max(200.0), 78.0),
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(content)
                        .layout(Layout::top_down(Align::Min)),
                    |ui| {
                        ui.set_opacity(ctrl);
                        // ---- barra de progreso ----
                        let bar_rect = ui
                            .allocate_exact_size(
                                Vec2::new(ui.available_width(), 22.0),
                                Sense::hover(),
                            )
                            .0;
                        let duration = session.duration.max(0.0);
                        let pos_now = session.display_position();
                        let mut slider_val = player.seek_drag.unwrap_or(pos_now);
                        let slider_rect = Rect::from_min_max(
                            egui::pos2(bar_rect.left(), bar_rect.center().y - 10.0),
                            egui::pos2(bar_rect.right(), bar_rect.center().y + 10.0),
                        );
                        if bottom_interactive && duration > 0.0 {
                            let sresp = slider_in_rect(
                                ui,
                                Id::unique("player_progress"),
                                &mut slider_val,
                                0.0,
                                duration,
                                slider_rect,
                                SliderStyle::progress(),
                            );
                            let s_hover_pos = sresp
                                .response
                                .hover_pos()
                                .or_else(|| sresp.response.interact_pointer_pos());
                            if (sresp.response.hovered() || sresp.response.dragged())
                                && sresp.response.hovered()
                            {
                                if let Some(p) = s_hover_pos {
                                    let t = ((p.x - slider_rect.left())
                                        / slider_rect.width().max(1.0))
                                    .clamp(0.0, 1.0)
                                        as f64;
                                    player.seek_hover = Some(t * duration);
                                }
                            } else if !sresp.response.dragged() {
                                player.seek_hover = None;
                            }
                            if sresp.drag_started || sresp.response.dragged() {
                                player.seek_drag = Some(slider_val);
                                player.seek_hover = Some(slider_val);
                                player.last_activity = now;
                            }
                            if sresp.drag_stopped {
                                if player.seek_drag.is_some() {
                                    session.seek_absolute(slider_val);
                                }
                                player.seek_drag = None;
                                player.last_activity = now;
                            }
                            // Clic simple sobre la barra: salta directamente al punto pulsado
                            // (antes solo se buscaba al arrastrar y soltar, por lo que un clic
                            // en un minuto concreto no hacía nada).
                            if sresp.response.clicked() {
                                session.seek_absolute(slider_val);
                                player.last_activity = now;
                            }
                            // Burbuja con el tiempo bajo el cursor o durante el arrastre.
                            let preview = if sresp.response.dragged() {
                                Some(slider_val)
                            } else if sresp.response.hovered() {
                                player.seek_hover
                            } else {
                                None
                            };
                            if let Some(shown) = preview {
                                let frac = if duration > 0.0 {
                                    (shown / duration).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                let x = slider_rect.left() + slider_rect.width() * frac as f32;
                                let text = format_time(shown);
                                let g = ui.painter().layout_no_wrap(
                                    text,
                                    ty::semibold(12.0),
                                    theme::TEXT,
                                );
                                let bw = g.size().x + 16.0;
                                let bubble = Rect::from_center_size(
                                    egui::pos2(
                                        x.clamp(
                                            slider_rect.left() + bw * 0.5,
                                            slider_rect.right() - bw * 0.5,
                                        ),
                                        bar_rect.top() - 12.0,
                                    ),
                                    Vec2::new(bw, 22.0),
                                );
                                ui.painter().rect_filled(
                                    bubble,
                                    theme::rounded(theme::R_SM),
                                    Color32::from_black_alpha(215),
                                );
                                let gh = g.size().y;
                                ui.painter().galley(
                                    egui::pos2(
                                        bubble.center().x - g.size().x * 0.5,
                                        bubble.center().y - gh * 0.5,
                                    ),
                                    g,
                                    theme::TEXT,
                                );
                            }
                        } else {
                            let frac = if duration > 0.0 {
                                (pos_now / duration).clamp(0.0, 1.0) as f32
                            } else {
                                0.0
                            };
                            let track = Rect::from_center_size(
                                bar_rect.center(),
                                Vec2::new(bar_rect.width(), 4.0),
                            );
                            // Pista semitransparente con sombra oscura fina: visible tanto sobre
                            // fotogramas negros como blancos.
                            ui.painter().rect_filled(
                                track.expand2(Vec2::new(0.0, 1.0)),
                                3.0,
                                Color32::from_black_alpha(70),
                            );
                            progress_bar(
                                ui.painter(),
                                track,
                                frac,
                                theme::with_alpha(theme::TEXT, 0.34),
                                theme::ACCENT,
                            );
                        }
                        ui.add_space(2.0);

                        // ---- fila de controles ----
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let playing = matches!(session.state, PlaybackState::Playing);
                            if bottom_interactive {
                                let (g, tip) = if playing {
                                    (icons::PAUSE, "Pausar (Espacio)")
                                } else {
                                    (icons::PLAY, "Reproducir (Espacio)")
                                };
                                if round_icon_button(ui, g, 42.0, 19.0, true, Some(tip)).clicked() {
                                    let _ = session.toggle_pause();
                                    player.last_activity = now;
                                }
                                if chrome_icon_button(
                                    ui,
                                    icons::SKIP_BACK,
                                    prev_exists,
                                    "Episodio anterior (P)",
                                )
                                .clicked()
                                    && prev_exists
                                {
                                    act_prev = true;
                                }
                                if chrome_icon_button(
                                    ui,
                                    icons::SKIP_FORWARD,
                                    next_exists,
                                    "Episodio siguiente (N)",
                                )
                                .clicked()
                                    && next_exists
                                {
                                    act_next = true;
                                }
                            }
                            ui.add_space(6.0);
                            // Tiempos con ancho estable: hora actual alineada a la izquierda en
                            // una caja de ancho fijo y duración alineada a la derecha.
                            let cur_txt = format_time(player.seek_drag.unwrap_or(pos_now));
                            let total_txt = if duration > 0.0 {
                                format!(" / {}", format_time(duration))
                            } else {
                                " / --:--".to_string()
                            };
                            let cur_g =
                                ui.painter()
                                    .layout_no_wrap(cur_txt, ty::medium(12.5), theme::TEXT);
                            let tot_g = ui.painter().layout_no_wrap(
                                total_txt,
                                ty::regular(12.5),
                                theme::TEXT_ON_MEDIA_SECONDARY,
                            );
                            let cur_w = 46.0_f32.max(cur_g.size().x);
                            let tot_w = tot_g.size().x;
                            let time_rect = ui
                                .allocate_exact_size(Vec2::new(cur_w + tot_w, 22.0), Sense::hover())
                                .0;
                            let cy = time_rect.center().y;
                            let cgh = cur_g.size().y;
                            let tgh = tot_g.size().y;
                            ui.painter().galley(
                                Pos2::new(time_rect.left(), cy - cgh * 0.5),
                                cur_g,
                                theme::TEXT,
                            );
                            ui.painter().galley(
                                Pos2::new(time_rect.left() + cur_w, cy - tgh * 0.5),
                                tot_g,
                                theme::TEXT_ON_MEDIA_SECONDARY,
                            );

                            // ---- grupo derecho ----
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if bottom_interactive {
                                    let fs_icon = if is_fullscreen {
                                        icons::MINIMIZE
                                    } else {
                                        icons::MAXIMIZE
                                    };
                                    if round_icon_button(
                                        ui,
                                        fs_icon,
                                        38.0,
                                        17.0,
                                        false,
                                        Some("Pantalla completa (F)"),
                                    )
                                    .clicked()
                                    {
                                        act_fullscreen = true;
                                    }
                                    let menu_open = player.menu == Some(PlayerMenu::Settings);
                                    let gear_resp = round_icon_button(
                                        ui,
                                        icons::SETTINGS,
                                        38.0,
                                        18.0,
                                        false,
                                        Some("Configuración"),
                                    );
                                    if gear_resp.clicked() {
                                        if menu_open {
                                            player.menu = None;
                                        } else {
                                            player.menu = Some(PlayerMenu::Settings);
                                            player.menu_anchor = Some(gear_resp.rect);
                                        }
                                        player.last_activity = now;
                                    }
                                    let has_subs = session.has_subtitles();
                                    if round_icon_button(
                                        ui,
                                        icons::CAPTIONS,
                                        38.0,
                                        18.0,
                                        false,
                                        Some(if has_subs {
                                            "Subtítulos (C)"
                                        } else {
                                            "Sin pistas de subtítulos"
                                        }),
                                    )
                                    .clicked()
                                    {
                                        if has_subs {
                                            session.toggle_subtitles();
                                            let on =
                                                session.subtitle_tracks.iter().any(|t| t.selected);
                                            show_hint!(
                                                player,
                                                Some(icons::CAPTIONS),
                                                if on {
                                                    "Subtítulos activados"
                                                } else {
                                                    "Subtítulos desactivados"
                                                },
                                                now
                                            );
                                        } else {
                                            show_hint!(
                                                player,
                                                Some(icons::CAPTIONS),
                                                "Sin subtítulos disponibles",
                                                now
                                            );
                                        }
                                    }
                                    // Volumen: botón de silencio + slider (orden visual: slider, botón).
                                    let vol_icon = volume_icon(session.volume, session.muted);
                                    if round_icon_button(
                                        ui,
                                        vol_icon,
                                        36.0,
                                        18.0,
                                        false,
                                        Some("Silenciar (M)"),
                                    )
                                    .clicked()
                                    {
                                        session.toggle_mute();
                                        update_volume_osd(
                                            &mut player.osd,
                                            &mut player.last_volume_level,
                                            session.volume as f32,
                                            session.muted,
                                            now,
                                            reduced,
                                        );
                                    }
                                    let slider_area = ui
                                        .allocate_exact_size(Vec2::new(86.0, 36.0), Sense::hover())
                                        .0;
                                    let srect = Rect::from_center_size(
                                        slider_area.center(),
                                        Vec2::new(80.0, 24.0),
                                    );
                                    let mut vol = session.volume;
                                    let vr = slider_in_rect(
                                        ui,
                                        Id::unique("player_volume"),
                                        &mut vol,
                                        0.0,
                                        100.0,
                                        srect,
                                        SliderStyle::volume(),
                                    );
                                    if vr.changed {
                                        session.set_volume(vol);
                                        update_volume_osd(
                                            &mut player.osd,
                                            &mut player.last_volume_level,
                                            session.volume as f32,
                                            session.muted,
                                            now,
                                            reduced,
                                        );
                                    }
                                }
                            });
                        });
                    },
                );
            }

            // Zonas interactivas de las barras (para no capturar clics sobre ellas como vídeo
            // y para mantener los controles visibles mientras el puntero está encima).
            player.top_rect = if show_top && (!ready || ctrl > 0.35) {
                Some(top_rect)
            } else {
                None
            };
            player.bottom_rect = if show_bottom && ctrl > 0.35 {
                Some(bottom_rect)
            } else {
                None
            };

            // ------------------------------------------------ componentes flotantes
            // Siguiente episodio (últimos 15 s) y botón de AniSkip en la esquina inferior
            // derecha; suben suavemente cuando aparece la barra de controles.
            if ready {
                let base_bottom = window.bottom() - FLOATING_MARGIN - BOTTOM_BAR_HEIGHT * ctrl;
                let autoplay_rem = if cfg.autoplay_next && next_exists {
                    session.autoplay_remaining()
                } else {
                    None
                };
                let next_wanted = autoplay_rem.is_some();
                let skip_iv = session.skip_button_interval(cfg);
                let skip_wanted = skip_iv.is_some();

                player.next_anim.animate_to(
                    if next_wanted { 1.0 } else { 0.0 },
                    now,
                    animations::D_MENU,
                    Easing::EaseOut,
                    reduced,
                );
                let next_t = player.next_anim.update(now);
                player.skip_anim.animate_to(
                    if skip_wanted { 1.0 } else { 0.0 },
                    now,
                    animations::D_MENU,
                    Easing::EaseOut,
                    reduced,
                );
                let skip_t = player.skip_anim.update(now);
                if player.next_anim.is_animating() || player.skip_anim.is_animating() {
                    ctx.request_repaint();
                }

                let mut stack_bottom = base_bottom;
                if next_t > 0.02 {
                    let final_rect = Rect::from_min_size(
                        Pos2::new(
                            window.right() - FLOATING_MARGIN - NEXT_CARD_WIDTH,
                            base_bottom - NEXT_CARD_HEIGHT,
                        ),
                        Vec2::new(NEXT_CARD_WIDTH, NEXT_CARD_HEIGHT),
                    );
                    let shift = (1.0 - next_t) * 8.0;
                    let rect = final_rect.translate(Vec2::new(0.0, shift));
                    if let Some(next_num) = next_episode {
                        let secs = autoplay_rem.unwrap_or(0.0).ceil().max(1.0) as i64;
                        if next_t > 0.35 {
                            if let Some(action) = paint_next_card(ui, rect, next_t, next_num, secs)
                            {
                                match action {
                                    NextCardAction::PlayNow => act_next = true,
                                    NextCardAction::Cancel => act_cancel_autoplay = true,
                                }
                            }
                        } else {
                            // Durante la entrada solo se pinta el fondo (sin interacción todavía).
                            ui.painter().rect_filled(
                                rect,
                                theme::rounded(theme::R_LG),
                                Color32::from_rgba_unmultiplied(14, 14, 17, (205.0 * next_t) as u8),
                            );
                        }
                    }
                    stack_bottom = final_rect.top() - FLOATING_GAP;
                }
                if skip_t > 0.02 {
                    if let Some(iv) = &skip_iv {
                        let label = iv.kind.button_label();
                        let w = skip_button_width(ui, label);
                        let final_rect = Rect::from_min_size(
                            Pos2::new(
                                window.right() - FLOATING_MARGIN - w,
                                stack_bottom - SKIP_BUTTON_HEIGHT,
                            ),
                            Vec2::new(w, SKIP_BUTTON_HEIGHT),
                        );
                        let shift = (1.0 - skip_t) * 8.0;
                        let rect = final_rect.translate(Vec2::new(0.0, shift));
                        if skip_t > 0.35 && paint_skip_button(ui, rect, label, skip_t, reduced) {
                            act_skip_now = true;
                        }
                    }
                }
            }

            // ------------------------------------------------ OSD (volumen / avisos)
            let mut keep_osd: Option<PlayerOsd> = None;
            if let Some(osd) = player.osd.take() {
                match osd {
                    PlayerOsd::Volume {
                        value,
                        muted,
                        started,
                        mut bar,
                    } => {
                        let age = now - started;
                        if age <= VOLUME_OSD_HOLD_SECS + OSD_FADE_OUT {
                            let t_in = (age / OSD_FADE_IN).min(1.0) as f32;
                            let t_out = if age <= VOLUME_OSD_HOLD_SECS {
                                1.0
                            } else {
                                (1.0 - (age - VOLUME_OSD_HOLD_SECS) / OSD_FADE_OUT).clamp(0.0, 1.0)
                                    as f32
                            };
                            let alpha = ease_out(t_in) * t_out;
                            let bar_val = bar.update(now);
                            if bar.is_animating() || age > VOLUME_OSD_HOLD_SECS {
                                ctx.request_repaint();
                            }
                            let pill_w = 246.0;
                            let pill_h = 42.0;
                            let pill = Rect::from_center_size(
                                Pos2::new(
                                    window.center().x,
                                    window.top() + 86.0_f32.min(window.height() * 0.16),
                                ),
                                Vec2::new(pill_w, pill_h),
                            )
                            .translate(Vec2::new(0.0, (1.0 - ease_out(t_in)) * 6.0));
                            let p = ui.painter();
                            p.rect_filled(
                                pill,
                                theme::rounded(theme::R_MD),
                                Color32::from_rgba_unmultiplied(10, 10, 12, (205.0 * alpha) as u8),
                            );
                            p.rect_stroke(
                                pill,
                                theme::rounded(theme::R_MD),
                                Stroke::new(1.0, theme::with_alpha(theme::LINE_STRONG, alpha)),
                                egui::StrokeKind::Inside,
                            );
                            let cy = pill.center().y;
                            // Icono
                            let icon_x = pill.left() + 15.0 + 9.0;
                            icons::paint(
                                p,
                                volume_icon(value as f64, muted),
                                Pos2::new(icon_x, cy),
                                18.0,
                                theme::with_alpha(theme::TEXT, alpha),
                            );
                            // Barra horizontal (color de acento), animada suavemente.
                            let bar_left = pill.left() + 15.0 + 18.0 + 12.0;
                            let bar_w = 118.0;
                            let track = Rect::from_min_size(
                                Pos2::new(bar_left, cy - 2.0),
                                Vec2::new(bar_w, 4.0),
                            );
                            let fill_color = if muted {
                                theme::with_alpha(theme::ACCENT, alpha * 0.55)
                            } else {
                                theme::with_alpha(theme::ACCENT, alpha)
                            };
                            progress_bar(
                                p,
                                track,
                                (bar_val / 100.0).clamp(0.0, 1.0),
                                theme::with_alpha(theme::TEXT, 0.18 * alpha),
                                fill_color,
                            );
                            // Porcentaje alineado a la derecha (ancho estable).
                            let pct = format!("{} %", value.round() as i32);
                            p.text(
                                Pos2::new(pill.right() - 15.0, cy),
                                Align2::RIGHT_CENTER,
                                pct,
                                ty::semibold(13.0),
                                theme::with_alpha(theme::TEXT, alpha),
                            );
                            keep_osd = Some(PlayerOsd::Volume {
                                value,
                                muted,
                                started,
                                bar,
                            });
                        }
                    }
                    PlayerOsd::Hint {
                        icon,
                        text,
                        started,
                    } => {
                        let age = now - started;
                        if age <= HINT_OSD_SECS + OSD_FADE_OUT {
                            let t_in = (age / OSD_FADE_IN).min(1.0) as f32;
                            let t_out = if age <= HINT_OSD_SECS {
                                1.0
                            } else {
                                (1.0 - (age - HINT_OSD_SECS) / OSD_FADE_OUT).clamp(0.0, 1.0) as f32
                            };
                            let a = ease_out(t_in) * t_out;
                            let g = ui.painter().layout_no_wrap(
                                text.clone(),
                                ty::semibold(14.0),
                                theme::TEXT,
                            );
                            let icon_w = if icon.is_some() { 22.0 } else { 0.0 };
                            let pill_w = 22.0 + icon_w + g.size().x + 22.0;
                            let pill = Rect::from_center_size(
                                Pos2::new(
                                    window.center().x,
                                    window.top() + 86.0_f32.min(window.height() * 0.16),
                                ),
                                Vec2::new(pill_w, 42.0),
                            )
                            .translate(Vec2::new(0.0, (1.0 - ease_out(t_in)) * 6.0));
                            let p = ui.painter();
                            p.rect_filled(
                                pill,
                                theme::rounded(theme::R_MD),
                                Color32::from_rgba_unmultiplied(10, 10, 12, (205.0 * a) as u8),
                            );
                            let mut x = pill.left() + 22.0;
                            if let Some(ig) = icon {
                                icons::paint(
                                    p,
                                    ig,
                                    Pos2::new(x + 9.0, pill.center().y),
                                    18.0,
                                    theme::with_alpha(theme::TEXT, a),
                                );
                                x += icon_w;
                            }
                            let gg = ui.painter().layout_no_wrap(
                                text.clone(),
                                ty::semibold(14.0),
                                theme::with_alpha(theme::TEXT, a),
                            );
                            let gh = gg.size().y;
                            ui.painter().galley(
                                Pos2::new(x, pill.center().y - gh * 0.5),
                                gg,
                                theme::with_alpha(theme::TEXT, a),
                            );
                            ctx.request_repaint();
                            keep_osd = Some(PlayerOsd::Hint {
                                icon,
                                text,
                                started,
                            });
                        }
                    }
                }
            }
            player.osd = keep_osd;

            // ------------------------------------------------ menú de configuración
            if player.menu == Some(PlayerMenu::Settings) {
                let anchor = player.menu_anchor.unwrap_or_else(|| {
                    Rect::from_min_size(
                        Pos2::new(window.right() - 420.0, window.bottom() - 160.0),
                        Vec2::new(60.0, 36.0),
                    )
                });
                let popup_w = 372.0;
                let pop = components::popover_above(
                    ui,
                    Id::unique("player_settings_popup"),
                    anchor,
                    popup_w,
                    true,
                    |ui| {
                        let mut switch: Option<Embed> = None;
                        let popup_now = ui.input(|i| i.time);
                        egui::ScrollArea::vertical()
                            .id_salt("player_settings_scroll")
                            .max_height((window.height() - 200.0).max(220.0))
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                // ---- Velocidad ----
                                popup_label(ui, "Velocidad");
                                let speeds = [0.5_f64, 0.75, 1.0, 1.25, 1.5, 2.0];
                                let labels = ["0.5×", "0.75×", "1×", "1.25×", "1.5×", "2×"];
                                let mut sel = speeds
                                    .iter()
                                    .position(|s| (s - session.speed).abs() < 0.01)
                                    .unwrap_or(2);
                                if segmented(ui, "speed_seg", &labels, &mut sel) {
                                    session.set_speed(speeds[sel]);
                                    show_hint!(
                                        player,
                                        None,
                                        format!("Velocidad {}×", labels[sel]),
                                        popup_now
                                    );
                                }
                                ui.add_space(10.0);

                                // ---- Audio ----
                                popup_label(ui, "Pista de audio");
                                if session.audio_tracks.is_empty() {
                                    popup_note(
                                        ui,
                                        "El archivo no declara pistas de audio seleccionables.",
                                    );
                                } else {
                                    let tracks = session.audio_tracks.clone();
                                    for t in &tracks {
                                        if menu_item(
                                            ui,
                                            &t.label,
                                            t.selected,
                                            Some(icons::AUDIO_LINES),
                                        ) {
                                            session.select_audio(t.id);
                                        }
                                    }
                                }
                                ui.add_space(10.0);

                                // ---- Subtítulos ----
                                popup_label(ui, "Subtítulos");
                                let any_sub_selected =
                                    session.subtitle_tracks.iter().any(|t| t.selected);
                                if menu_item(ui, "Desactivados", !any_sub_selected, None) {
                                    session.select_subtitle(None);
                                }
                                if session.subtitle_tracks.is_empty() {
                                    popup_note(
                                        ui,
                                        "Este episodio no incluye pistas de subtítulos.",
                                    );
                                } else {
                                    let subs = session.subtitle_tracks.clone();
                                    for t in &subs {
                                        if menu_item(
                                            ui,
                                            &t.label,
                                            t.selected,
                                            Some(icons::CAPTIONS),
                                        ) {
                                            session.select_subtitle(Some(t.id));
                                        }
                                    }
                                }
                                ui.add_space(10.0);

                                // ---- Servidor (solo cuando hay más de una fuente real) ----
                                if session.all_candidates.len() > 1 {
                                    popup_label(ui, "Servidor");
                                    let cands = session.all_candidates.clone();
                                    let current_url =
                                        session.current_embed.as_ref().map(|e| e.url.clone());
                                    for c in &cands {
                                        let selected =
                                            current_url.as_deref() == Some(c.url.as_str());
                                        let label = format!("{} · {}", c.name, c.audio);
                                        if menu_item(
                                            ui,
                                            &label,
                                            selected,
                                            Some(icons::MONITOR_PLAY),
                                        ) {
                                            switch = Some(c.clone());
                                        }
                                    }
                                }
                            });
                        switch
                    },
                );
                if let Some(embed) = pop.inner {
                    act_switch = Some(embed);
                    player.menu = None;
                }
                let inside = pop.response.contains_pointer();
                let anchor_hover = pointer_pos.map(|p| anchor.contains(p)).unwrap_or(false);
                if ctx.input(|i| i.pointer.any_click()) && !inside && !anchor_hover {
                    player.menu = None;
                }
            }

            // ------------------------------------------------ acciones directas de sesión
            if act_cancel_autoplay {
                session.cancel_autoplay();
            }
            if act_skip_now {
                if let Some(kind) = session.skip_active() {
                    show_hint!(player, Some(icons::SKIP_FORWARD), kind.skipped_label(), now);
                }
            }
        }

        // ------------------------------------------------ acciones diferidas
        if let Some(embed) = act_switch {
            if let Some(p) = self.player.as_mut() {
                let sid = p.session.session_id;
                p.last_activity = now;
                let action = p.session.select_candidate(embed);
                self.handle_attempt(sid, action);
            }
        } else if act_retry {
            self.retry_playback();
        } else if act_prev {
            self.play_relative_episode(-1);
        } else if act_next {
            self.play_relative_episode(1);
        } else if act_fullscreen {
            self.toggle_fullscreen();
        } else if act_exit {
            self.exit_player();
        }

        // Ocultar el cursor junto con los controles cuando se está reproduciendo.
        if let Some(p) = &self.player {
            let ready_playing = matches!(p.session.state, PlaybackState::Playing);
            if ready_playing
                && p.controls.value <= 0.01
                && p.menu.is_none()
                && p.pending_click_at.is_none()
            {
                ctx.set_cursor_icon(CursorIcon::None);
            }
        }
    }

    fn player_error_screen(&mut self, ui: &mut Ui, window: Rect, msg: &str) {
        let mut back = false;
        ui.painter().rect_filled(window, 0, Color32::BLACK);
        let box_rect = Rect::from_center_size(
            window.center(),
            Vec2::new((window.width() - 48.0).min(600.0), 300.0),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(box_rect)
                .layout(Layout::top_down(Align::Center)),
            |ui| {
                ui.add_space(16.0);
                icons::paint_in(
                    ui.painter(),
                    icons::CIRCLE_ALERT,
                    Rect::from_min_size(ui.cursor().min, Vec2::new(44.0, 44.0)),
                    34.0,
                    theme::DANGER,
                );
                ui.add_space(52.0);
                ui.label(
                    egui::RichText::new("El reproductor no está disponible")
                        .font(ty::display_bold(22.0))
                        .color(theme::TEXT),
                );
                ui.add_space(8.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(msg)
                            .font(ty::regular(13.5))
                            .color(theme::TEXT_SECONDARY),
                    )
                    .wrap(),
                );
                ui.add_space(18.0);
                if Button::secondary("Volver")
                    .icon(icons::ARROW_LEFT)
                    .height(40.0)
                    .show(ui)
                    .clicked()
                {
                    back = true;
                }
            },
        );
        if back {
            self.exit_player();
        }
    }
}

fn popup_label(ui: &mut Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .font(ty::semibold(12.0))
            .color(theme::TEXT_MUTED),
    );
    ui.add_space(3.0);
}

fn popup_note(ui: &mut Ui, text: &str) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(text)
                .font(ty::regular(12.5))
                .color(theme::TEXT_MUTED),
        )
        .wrap(),
    );
    ui.add_space(2.0);
}

/// Botón de icono para la barra del reproductor con estado deshabilitado visible.
fn chrome_icon_button(ui: &mut Ui, glyph: &str, enabled: bool, tooltip: &str) -> egui::Response {
    if enabled {
        icon_button(ui, glyph, 38.0, 20.0, false, Some(tooltip))
    } else {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
        icons::paint_in(
            ui.painter(),
            glyph,
            rect,
            20.0,
            theme::with_alpha(theme::TEXT_MUTED, 0.45),
        );
        resp
    }
}

fn skip_button_width(ui: &Ui, label: &str) -> f32 {
    let g = ui
        .painter()
        .layout_no_wrap(label.to_owned(), ty::semibold(13.5), theme::TEXT);
    16.0 + 8.0 + g.size().x + 32.0
}

/// Botón flotante "Saltar opening/ending/resumen": fondo oscuro translúcido, borde discreto,
/// icono vectorial + texto centrados verticalmente y hover suave.
fn paint_skip_button(ui: &mut Ui, rect: Rect, label: &str, alpha: f32, reduced: bool) -> bool {
    let id = Id::unique(("player_skip_btn", label));
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hover = hover_factor(ui, id.with("hov"), resp.hovered(), reduced);
    let p = ui.painter();
    let fill = Color32::from_rgba_unmultiplied(
        12,
        12,
        14,
        (200.0 * alpha + 40.0 * hover * alpha).min(255.0) as u8,
    );
    p.rect_filled(rect, theme::rounded(theme::R_MD), fill);
    p.rect_stroke(
        rect,
        theme::rounded(theme::R_MD),
        Stroke::new(
            1.0,
            theme::with_alpha(theme::LINE_STRONG, alpha * (0.8 + 0.2 * hover)),
        ),
        egui::StrokeKind::Inside,
    );
    if resp.has_focus() {
        p.rect_stroke(
            rect.expand(1.5),
            theme::rounded(theme::R_MD + 1),
            Stroke::new(1.5, theme::with_alpha(theme::ACCENT, alpha)),
            egui::StrokeKind::Outside,
        );
    }
    let font = ty::semibold(13.5);
    let text_color = theme::with_alpha(theme::mix(theme::TEXT, Color32::WHITE, hover * 0.5), alpha);
    let galley = p.layout_no_wrap(label.to_owned(), font, text_color);
    let content_w = 16.0 + 8.0 + galley.size().x;
    let start_x = rect.center().x - content_w * 0.5;
    let cy = rect.center().y;
    let icon_color = theme::with_alpha(
        if hover > 0.02 {
            theme::mix(theme::ACCENT, theme::ACCENT_HOVER, hover)
        } else {
            theme::ACCENT
        },
        alpha,
    );
    // El icono se centra ópticamente sobre su tinta (ver icons::paint).
    icons::paint(
        p,
        icons::SKIP_FORWARD,
        Pos2::new(start_x + 8.0, cy),
        16.0,
        icon_color,
    );
    let gh = galley.size().y;
    p.galley(
        Pos2::new(start_x + 16.0 + 8.0, cy - gh * 0.5),
        galley,
        text_color,
    );
    resp.clicked()
}

/// Tarjeta compacta "Siguiente episodio" con cuenta atrás, "Reproducir ahora" y cancelar.
fn paint_next_card(
    ui: &mut Ui,
    rect: Rect,
    alpha: f32,
    next_episode: i32,
    seconds_left: i64,
) -> Option<NextCardAction> {
    // Consume los clics sobre el fondo de la tarjeta para que no actúen sobre el vídeo.
    let _ = ui.interact(rect, Id::unique("next_card_bg"), Sense::click());
    let p = ui.painter();
    p.rect_filled(
        rect,
        theme::rounded(theme::R_LG),
        Color32::from_rgba_unmultiplied(12, 12, 14, (208.0 * alpha).min(255.0) as u8),
    );
    p.rect_stroke(
        rect,
        theme::rounded(theme::R_LG),
        Stroke::new(1.0, theme::with_alpha(theme::LINE_STRONG, alpha)),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink2(Vec2::new(14.0, 12.0));
    let mut action: Option<NextCardAction> = None;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.set_opacity(alpha);
            ui.spacing_mut().item_spacing.y = 4.0;
            // Fila 1: etiqueta + cerrar/cancelar.
            ui.horizontal(|ui| {
                ui.set_height(24.0);
                ui.label(
                    egui::RichText::new("Siguiente episodio")
                        .font(ty::medium(12.0))
                        .color(theme::TEXT_SECONDARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(
                        ui,
                        icons::X,
                        24.0,
                        14.0,
                        false,
                        Some("Cancelar reproducción automática"),
                    )
                    .clicked()
                    {
                        action = Some(NextCardAction::Cancel);
                    }
                });
            });
            // Fila 2: número de episodio.
            ui.label(
                egui::RichText::new(format!("Episodio {next_episode}"))
                    .font(ty::display_semibold(17.0))
                    .color(theme::TEXT),
            );
            // Fila 3: cuenta atrás + reproducir ahora.
            ui.horizontal(|ui| {
                ui.set_height(30.0);
                ui.label(
                    egui::RichText::new(format!("Comienza en {seconds_left} s"))
                        .font(ty::regular(12.0))
                        .color(theme::TEXT_SECONDARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if Button::primary("Reproducir ahora")
                        .height(28.0)
                        .show(ui)
                        .clicked()
                    {
                        action = Some(NextCardAction::PlayNow);
                    }
                });
            });
        },
    );
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_rect_conserva_aspecto_y_centra() {
        let outer = Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 1000.0));
        let r = fit_rect(outer, 16.0 / 9.0);
        assert_eq!(r.width(), 1440.0);
        assert!((r.height() - 810.0).abs() < 1.0);
        assert!((r.center().x - 720.0).abs() < 0.01);
        assert!((r.center().y - 500.0).abs() < 0.01);

        let wide = Rect::from_min_size(Pos2::ZERO, Vec2::new(2000.0, 900.0));
        let r2 = fit_rect(wide, 16.0 / 9.0);
        assert_eq!(r2.height(), 900.0);
        assert!((r2.width() - 1600.0).abs() < 1.0);
        assert!((r2.center().x - 1000.0).abs() < 0.01);
    }

    #[test]
    fn una_muesca_de_rueda_produce_un_solo_paso() {
        let (mut la, mut pa) = (0.0f32, 0.0f32);
        assert_eq!(wheel_volume_steps(1.0, 0.0, &mut la, &mut pa), 1);
        assert_eq!(wheel_volume_steps(1.0, 0.0, &mut la, &mut pa), 1);
        assert_eq!(wheel_volume_steps(-1.0, 0.0, &mut la, &mut pa), -1);
        assert_eq!(wheel_volume_steps(0.0, 0.0, &mut la, &mut pa), 0);
    }

    #[test]
    fn rueda_de_alta_precision_acumula_sin_multiplicar() {
        let (mut la, mut pa) = (0.0f32, 0.0f32);
        // Pequeños deltas de touchpad: 15 + 15 + 15 puntos → un único paso al superar 40.
        assert_eq!(wheel_volume_steps(0.0, 15.0, &mut la, &mut pa), 0);
        assert_eq!(wheel_volume_steps(0.0, 15.0, &mut la, &mut pa), 0);
        assert_eq!(wheel_volume_steps(0.0, 15.0, &mut la, &mut pa), 1);
        assert!((pa - 5.0).abs() < 0.01);
        // Un gesto grande de 85 puntos (sobre los 5 acumulados = 90) = dos pasos, resto 10.
        assert_eq!(wheel_volume_steps(0.0, 85.0, &mut la, &mut pa), 2);
        assert!((pa - 10.0).abs() < 0.01);
        // Muescas fraccionarias de línea.
        assert_eq!(wheel_volume_steps(0.4, 0.0, &mut la, &mut pa), 0);
        assert_eq!(wheel_volume_steps(0.4, 0.0, &mut la, &mut pa), 0);
        assert_eq!(wheel_volume_steps(0.4, 0.0, &mut la, &mut pa), 1);
    }
}
