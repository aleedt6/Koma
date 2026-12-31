//! Pantalla de Inicio: héroe cinematográfico, Continuar viendo, Últimos episodios,
//! En emisión, Populares y Mejor valorados. Solo se muestran filas con datos reales.

use crate::app::{App, ExploreFilters};
use crate::models::{CatalogItem, DetailBundle};
use crate::services::home::RowKind;
use crate::ui::components::{self, Button, CardEnv};
use crate::ui::{icons, paint, theme, typography as ty};
use egui::{Align, Color32, Layout, Rect, ScrollArea, Sense, Ui, Vec2};

const CARD_GAP: f32 = 18.0;

/// Fila horizontal con scroll propio (rueda del ratón y barra fina al pasar el cursor).
fn horizontal_row(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    ScrollArea::horizontal()
        .id_salt(id)
        .auto_shrink([false, true])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = CARD_GAP;
                add(ui);
            });
        });
}

impl App {
    pub fn view_home(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        let reduced = self.cfg.reduced_motion;
        let appear = crate::ui::animations::screen_appear(
            ui,
            egui::Id::unique(("screen_anim", "home")),
            reduced,
        );

        let data = self.home.data.clone();
        if data.is_none() {
            let error = self.home.error.clone();
            self.view_home_placeholder(ui, error.as_deref(), now);
            return;
        }
        let data = data.expect("datos comprobados");
        ScrollArea::vertical()
            .id_salt("home_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = ui.available_width();
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space((1.0 - appear) * 8.0);
                if let Some(hero) = &data.hero {
                    let hero = hero.clone();
                    self.home_hero(ui, &hero, width, now, appear);
                }
                ui.add_space(26.0);

                // ---- Continuar viendo ----
                let continue_items: Vec<_> = self
                    .db
                    .continue_watching()
                    .into_iter()
                    .filter(|c| {
                        c.position >= self.cfg.resume_threshold_secs.min(4.0) && c.position > 0.0
                    })
                    .take(12)
                    .collect();
                if !continue_items.is_empty() {
                    self.home_section_container(ui, width, |app, ui| {
                        app.row_header(ui, "Continuar viendo", None);
                        app.continue_row(ui, &continue_items, now);
                    });
                    ui.add_space(30.0);
                }

                // ---- Últimos episodios ----
                if !data.latest.is_empty() {
                    let latest = data.latest.clone();
                    self.home_section_container(ui, width, |app, ui| {
                        app.row_header(ui, "Últimos episodios", None);
                        app.latest_row(ui, &latest, now);
                    });
                    ui.add_space(30.0);
                }

                // ---- Filas de catálogo ----
                for row in &data.rows {
                    let items = row.items.clone();
                    let kind = row.kind;
                    let (title, preset) = match kind {
                        RowKind::Airing => (
                            "En emisión",
                            Some(ExploreFilters {
                                status: "emision".into(),
                                order: "popular".into(),
                                ..Default::default()
                            }),
                        ),
                        RowKind::Popular => (
                            "Populares",
                            Some(ExploreFilters {
                                order: "popular".into(),
                                ..Default::default()
                            }),
                        ),
                        RowKind::TopRated => (
                            "Mejor valorados",
                            Some(ExploreFilters {
                                order: "score".into(),
                                ..Default::default()
                            }),
                        ),
                    };
                    let row_salt = match kind {
                        RowKind::Airing => "row_airing",
                        RowKind::Popular => "row_popular",
                        RowKind::TopRated => "row_top",
                    };
                    self.home_section_container(ui, width, |app, ui| {
                        app.row_header(ui, title, preset);
                        app.catalog_row(ui, row_salt, &items, now);
                    });
                    ui.add_space(30.0);
                }
                ui.add_space(20.0);
            });
    }

    fn view_home_placeholder(&mut self, ui: &mut Ui, error: Option<&str>, now: f64) {
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let h = (ui.available_height() - 40.0).max(420.0);
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
                let p = ui.painter();
                let cx = rect.center().x;
                let cy = rect.center().y - 20.0;
                if let Some(err) = error {
                    icons::paint(
                        p,
                        icons::WIFI_OFF,
                        egui::pos2(cx, cy - 36.0),
                        34.0,
                        theme::TEXT_MUTED,
                    );
                    p.text(
                        egui::pos2(cx, cy + 4.0),
                        egui::Align2::CENTER_CENTER,
                        "No se pudo cargar el catálogo",
                        ty::display_bold(22.0),
                        theme::TEXT,
                    );
                    components::wrapped_text_centered(
                        p,
                        err,
                        cx,
                        cy + 24.0,
                        ty::regular(14.0),
                        theme::TEXT_SECONDARY,
                        520.0,
                        3,
                    );
                    let btn_rect =
                        Rect::from_center_size(egui::pos2(cx, cy + 92.0), Vec2::new(200.0, 38.0));
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(btn_rect)
                            .layout(Layout::top_down(Align::Center)),
                    );
                    if Button::primary("Reintentar")
                        .icon(icons::REFRESH_CW)
                        .show(&mut child)
                        .clicked()
                    {
                        self.home.error = None;
                        self.spawn_home();
                    }
                } else {
                    paint::spinner(p, egui::pos2(cx, cy - 16.0), 15.0, now, theme::ACCENT, 2.4);
                    p.text(
                        egui::pos2(cx, cy + 24.0),
                        egui::Align2::CENTER_CENTER,
                        "Cargando catálogo…",
                        ty::medium(14.0),
                        theme::TEXT_SECONDARY,
                    );
                    ui.ctx().request_repaint();
                }
            });
    }

    /// Contenedor centrado con ancho máximo y relleno lateral.
    fn home_section_container(
        &mut self,
        ui: &mut Ui,
        width: f32,
        add: impl FnOnce(&mut Self, &mut Ui),
    ) {
        let side = if width > theme::CONTENT_MAX_WIDTH + 2.0 * theme::SIDE_PADDING {
            (width - theme::CONTENT_MAX_WIDTH) * 0.5
        } else {
            theme::SIDE_PADDING
        };
        let cw = (width - 2.0 * side).max(240.0);
        ui.allocate_ui_with_layout(
            Vec2::new(width, 0.0),
            Layout::left_to_right(Align::Min),
            |ui| {
                ui.add_space(side);
                ui.allocate_ui_with_layout(
                    Vec2::new(cw, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(cw);
                        add(self, ui);
                    },
                );
            },
        );
    }

    fn row_header(&mut self, ui: &mut Ui, title: &str, preset: Option<ExploreFilters>) {
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
        ui.painter().text(
            egui::pos2(rect.left(), rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            ty::display_bold(21.0),
            theme::TEXT,
        );
        if let Some(filters) = preset {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            if Button::ghost("Ver todo")
                .icon_after(icons::CHEVRON_RIGHT)
                .height(32.0)
                .show(&mut child)
                .clicked()
            {
                self.open_explore_with(filters);
            }
        }
        ui.add_space(10.0);
    }

    fn continue_row(&mut self, ui: &mut Ui, items: &[crate::database::ContinueItem], now: f64) {
        let card_w = 292.0;
        let reduced = self.cfg.reduced_motion;
        let mut start: Option<(String, i32)> = None;
        let mut open_slug: Option<String> = None;
        {
            let mut env = CardEnv {
                images: &mut self.images,
                providers: &self.providers,
                bus: &self.bus,
                reduced_motion: reduced,
                now,
            };
            horizontal_row(ui, "row_continue", |ui| {
                for item in items {
                    let thumb = if item.thumbnail.is_empty() {
                        format!(
                            "https://cdn.animeav1.com/screenshots/{}/{}.jpg",
                            item.state.anime_id, item.episode
                        )
                    } else {
                        item.thumbnail.clone()
                    };
                    let progress = if item.duration > 0.0 {
                        Some((item.position / item.duration) as f32)
                    } else {
                        None
                    };
                    let remaining = if item.duration > 0.0 {
                        format!(
                            "Episodio {} · {} restantes",
                            item.episode,
                            components::format_time((item.duration - item.position).max(0.0))
                        )
                    } else {
                        format!("Episodio {}", item.episode)
                    };
                    let resp = components::wide_card(
                        ui,
                        &mut env,
                        &item.state.title,
                        &remaining,
                        &thumb,
                        card_w,
                        16.0 / 9.0,
                        progress,
                        true,
                    );
                    if resp.clicked() {
                        start = Some((item.state.slug.clone(), item.episode));
                    }
                    // Clic con botón secundario: abrir la ficha sin reproducir.
                    if resp.secondary_clicked() {
                        open_slug = Some(item.state.slug.clone());
                    }
                }
            });
        }
        if let Some(slug) = open_slug {
            self.open_detail(&slug);
        } else if let Some((slug, ep)) = start {
            self.play_external(&slug, ep);
        }
    }

    fn latest_row(&mut self, ui: &mut Ui, items: &[crate::models::EpisodeRelease], now: f64) {
        let card_w = 252.0;
        let reduced = self.cfg.reduced_motion;
        let mut clicked: Option<(String, i32)> = None;
        {
            let mut env = CardEnv {
                images: &mut self.images,
                providers: &self.providers,
                bus: &self.bus,
                reduced_motion: reduced,
                now,
            };
            horizontal_row(ui, "row_latest", |ui| {
                for rel in items {
                    let resp = components::wide_card(
                        ui,
                        &mut env,
                        &rel.anime_title,
                        &format!("Episodio {}", rel.number),
                        &rel.thumbnail_url(),
                        card_w,
                        3.0 / 2.0,
                        None,
                        true,
                    );
                    if resp.clicked() {
                        clicked = Some((rel.anime_slug.clone(), rel.number));
                    }
                }
            });
        }
        if let Some((slug, ep)) = clicked {
            self.play_external(&slug, ep);
        }
    }

    fn catalog_row(&mut self, ui: &mut Ui, salt: &str, items: &[CatalogItem], now: f64) {
        let card_w = 158.0;
        let reduced = self.cfg.reduced_motion;
        let mut clicked: Option<String> = None;
        {
            let mut env = CardEnv {
                images: &mut self.images,
                providers: &self.providers,
                bus: &self.bus,
                reduced_motion: reduced,
                now,
            };
            horizontal_row(ui, salt, |ui| {
                for item in items {
                    let resp = components::poster_card(
                        ui,
                        &mut env,
                        &item.title,
                        &item.cover,
                        &item.kind,
                        card_w,
                    );
                    if resp.clicked() {
                        clicked = Some(item.slug.clone());
                    }
                }
            });
        }
        if let Some(slug) = clicked {
            self.open_detail(&slug);
        }
    }

    /// Héroe cinematográfico: banner real (AniList validado) o composición con portada.
    fn home_hero(&mut self, ui: &mut Ui, hero: &DetailBundle, width: f32, now: f64, appear: f32) {
        let _ = now;
        let height = (width * 0.34).clamp(350.0, 500.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let detail = &hero.detail;
        let pad = if width > theme::CONTENT_MAX_WIDTH + 2.0 * theme::SIDE_PADDING {
            (width - theme::CONTENT_MAX_WIDTH) * 0.5
        } else {
            theme::SIDE_PADDING
        };
        let content_w = (width - 2.0 * pad).max(320.0);
        let x = rect.left() + pad;

        // Fondo base.
        ui.painter().rect_filled(rect, 0, theme::BG);
        let has_banner = hero.banner_url().is_some();
        if let Some(banner) = hero.banner_url() {
            self.images
                .paint(ui, &self.providers, &self.bus, banner, rect, 0, 1.0);
        } else {
            // Sin banner: degradado cálido + portada grande a la derecha.
            let p = ui.painter_at(rect);
            paint::gradient_rect(
                &p,
                rect,
                true,
                &[
                    (0.0, theme::SURFACE_1),
                    (0.45, theme::BG),
                    (1.0, Color32::from_rgb(0x14, 0x0E, 0x0D)),
                ],
            );
            let poster_h = (height * 0.74).min(360.0);
            let poster_w = (poster_h * 2.0 / 3.0).round();
            let prect = Rect::from_min_size(
                egui::pos2(
                    rect.right() - pad - poster_w,
                    rect.center().y - poster_h * 0.5,
                ),
                Vec2::new(poster_w, poster_h),
            );
            ui.painter().rect_filled(
                prect.translate(Vec2::new(0.0, 12.0)).expand(4.0),
                theme::rounded(theme::R_XL + 2),
                Color32::from_black_alpha(120),
            );
            self.images.paint(
                ui,
                &self.providers,
                &self.bus,
                hero.best_cover(),
                prect,
                theme::R_XL,
                1.0,
            );
        }

        // Scrims de protección de lectura (solo sobre la imagen).
        let p = ui.painter_at(rect);
        if has_banner {
            paint::gradient_rect(
                &p,
                rect,
                true,
                &[
                    (0.0, theme::with_alpha(theme::BG, 0.97)),
                    (0.34, theme::with_alpha(theme::BG, 0.86)),
                    (0.60, theme::with_alpha(theme::BG, 0.30)),
                    (1.0, theme::with_alpha(theme::BG, 0.08)),
                ],
            );
        }
        paint::gradient_rect(
            &p,
            rect,
            false,
            &[
                (0.0, theme::with_alpha(theme::BG, 0.55)),
                (0.16, theme::with_alpha(theme::BG, 0.0)),
                (0.62, theme::with_alpha(theme::BG, 0.0)),
                (1.0, theme::BG),
            ],
        );

        // ---- Bloque de texto (se calcula de abajo hacia arriba) ----
        let title_font = ty::display_extrabold(if width < 1100.0 { 38.0 } else { 46.0 });
        let title_wrap = (content_w * 0.56).clamp(300.0, 680.0);
        let mut tjob = egui::text::LayoutJob::simple(
            detail.title.clone(),
            title_font,
            theme::TEXT,
            title_wrap,
        );
        tjob.wrap.max_rows = 2;
        tjob.wrap.overflow_character = Some('…');
        let title_galley = ui.painter().layout_job(tjob);

        let synopsis_src = detail.synopsis.trim();
        let synopsis_galley = if synopsis_src.is_empty() {
            None
        } else {
            let mut sjob = egui::text::LayoutJob::simple(
                synopsis_src.to_owned(),
                ty::regular(14.5),
                theme::TEXT_SECONDARY,
                title_wrap.min(560.0),
            );
            sjob.wrap.max_rows = 2;
            sjob.wrap.overflow_character = Some('…');
            Some(ui.painter().layout_job(sjob))
        };

        let meta_h = 20.0;
        let genre_line: String = detail
            .genres
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join("  ·  ");
        let genre_h = if genre_line.is_empty() { 0.0 } else { 20.0 };
        let synopsis_h = synopsis_galley.as_ref().map(|g| g.size().y).unwrap_or(0.0);
        let btn_h = 42.0;
        let mut total = meta_h + 10.0 + title_galley.size().y;
        if genre_h > 0.0 {
            total += 8.0 + genre_h;
        }
        if synopsis_h > 0.0 {
            total += 10.0 + synopsis_h;
        }
        total += 22.0 + btn_h;

        let bottom = rect.bottom() - 38.0;
        let mut y = (bottom - total).max(rect.top() + 20.0);
        let alpha_off = (1.0 - appear) * 8.0;
        y += alpha_off;

        // Meta: año · tipo · puntuación real.
        {
            let mut mx = x;
            let cy = y + meta_h * 0.5;
            if let Some(year) = detail.year {
                let g =
                    ui.painter()
                        .layout_no_wrap(year.to_string(), ty::semibold(13.5), theme::TEXT);
                let w = g.size().x;
                ui.painter()
                    .galley(egui::pos2(mx, cy - g.size().y * 0.5), g, theme::TEXT);
                mx += w + 14.0;
            }
            if !detail.kind.is_empty() {
                let g = ui.painter().layout_no_wrap(
                    detail.kind.clone(),
                    ty::semibold(13.5),
                    theme::TEXT_SECONDARY,
                );
                let w = g.size().x;
                ui.painter().galley(
                    egui::pos2(mx, cy - g.size().y * 0.5),
                    g,
                    theme::TEXT_SECONDARY,
                );
                mx += w + 14.0;
            }
            if let Some(rating) = detail.rating.filter(|r| *r > 0.0) {
                icons::paint(
                    ui.painter(),
                    icons::STAR,
                    egui::pos2(mx + 7.0, cy),
                    14.0,
                    theme::ACCENT,
                );
                mx += 19.0;
                let text = format!("{rating:.1}");
                let g = ui
                    .painter()
                    .layout_no_wrap(text, ty::semibold(13.5), theme::TEXT);
                ui.painter()
                    .galley(egui::pos2(mx, cy - g.size().y * 0.5), g, theme::TEXT);
            }
            y += meta_h + 10.0;
        }
        // Título.
        let th = title_galley.size().y;
        ui.painter()
            .galley(egui::pos2(x, y), title_galley, theme::TEXT);
        y += th;
        // Géneros.
        if genre_h > 0.0 {
            y += 8.0;
            ui.painter().text(
                egui::pos2(x, y + genre_h * 0.5),
                egui::Align2::LEFT_CENTER,
                genre_line,
                ty::medium(13.5),
                theme::TEXT_SECONDARY,
            );
            y += genre_h;
        }
        // Sinopsis.
        if let Some(g) = synopsis_galley {
            y += 10.0;
            let gh = g.size().y;
            ui.painter()
                .galley(egui::pos2(x, y), g, theme::TEXT_SECONDARY);
            y += gh;
        }
        y += 22.0;

        // Acciones: botón principal dinámico (Reproducir / Continuar) + Ver ficha.
        let (target_ep, primary_label, has_progress) = self.hero_primary_action(hero);
        let btn_rect =
            Rect::from_min_size(egui::pos2(x, y), Vec2::new(title_wrap.max(320.0), btn_h));
        let mut clicked_play = false;
        let mut clicked_detail = false;
        {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(btn_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            child.spacing_mut().item_spacing.x = 12.0;
            if Button::primary(&primary_label)
                .icon(icons::PLAY)
                .height(btn_h)
                .show(&mut child)
                .clicked()
            {
                clicked_play = true;
            }
            if Button::secondary("Ver ficha")
                .icon(icons::INFO)
                .height(btn_h)
                .show(&mut child)
                .clicked()
            {
                clicked_detail = true;
            }
            let _ = has_progress;
        }
        if clicked_play {
            let slug = detail.slug.clone();
            let bundle = hero.clone();
            // Instala la ficha (para que "Volver" regrese a ella) y reproduce.
            self.install_detail_bundle(&slug, bundle);
            self.play_from_detail(target_ep);
        } else if clicked_detail {
            let slug = detail.slug.clone();
            self.open_detail(&slug);
        }
    }

    /// Acción principal del héroe: (episodio, etiqueta, hay_progreso).
    fn hero_primary_action(&self, hero: &DetailBundle) -> (i32, String, bool) {
        let eps = hero.detail.sorted_episodes();
        let Some(first) = eps.first() else {
            return (1, "Sin episodios".into(), false);
        };
        let Some(state) = self.db.anime_state(hero.detail.id) else {
            return (first.number, "Reproducir".into(), false);
        };
        if state.completed {
            return (first.number, "Ver de nuevo".into(), true);
        }
        let last = state.last_episode.unwrap_or(first.number);
        let Some(pos) = eps.iter().position(|e| e.number == last) else {
            return (first.number, "Reproducir".into(), false);
        };
        let prog = self.db.episode_progress(hero.detail.id, last);
        let finished = prog
            .as_ref()
            .map(|p| p.watched || (p.duration > 0.0 && p.position >= p.duration * 0.9))
            .unwrap_or(false);
        if finished {
            let next = eps.get(pos + 1).map(|e| e.number).unwrap_or(last);
            if next != last {
                return (next, format!("Continuar · Episodio {next}"), false);
            }
            return (last, "Ver de nuevo".into(), true);
        }
        let has_pos = prog
            .as_ref()
            .map(|p| p.position >= self.cfg.resume_threshold_secs.max(1.0))
            .unwrap_or(false);
        if has_pos {
            (last, format!("Continuar · Episodio {last}"), true)
        } else {
            (last, "Reproducir".into(), true)
        }
    }
}
