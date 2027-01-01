//! Ficha integrada del anime: banner panorámico, portada, información real, selector de
//! temporada (secuelas/precuelas) y lista de episodios virtualizada para 1000+ episodios.

use crate::app::App;
use crate::database::EpisodeProgressRow;
use crate::models::EpisodeRef;
use crate::ui::components::{self, Button};
use crate::ui::{animations, icons, paint, theme, typography as ty};
use egui::{Align, Align2, Color32, CursorIcon, Layout, Rect, ScrollArea, Sense, Stroke, Ui, Vec2};

const EP_ROW_H: f32 = 86.0;
const EP_THUMB_W: f32 = 116.0;
const EP_THUMB_H: f32 = 66.0;

impl App {
    fn detail_side(width: f32) -> (f32, f32) {
        let side = if width > theme::CONTENT_MAX_WIDTH + 2.0 * theme::SIDE_PADDING {
            (width - theme::CONTENT_MAX_WIDTH) * 0.5
        } else {
            theme::SIDE_PADDING
        };
        (side, (width - 2.0 * side).max(240.0))
    }

    pub fn view_detail(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        let reduced = self.cfg.reduced_motion;
        let appear = animations::screen_appear(ui, egui::Id::unique("screen_anim_detail"), reduced);
        let Some(st) = self.detail.as_ref() else {
            return;
        };
        let slug = st.slug.clone();
        let bundle = st.bundle.clone();
        let error = st.error.clone();
        let progress = st.progress.clone();
        let favorite = st.favorite;
        let desc_expanded = st.desc_expanded;
        let season_open = st.season_open;

        let Some(bundle) = bundle else {
            // Sin datos todavía: carga o error.
            let width = ui.available_width();
            let area = ui.available_rect_before_wrap();
            let p = ui.painter_at(area);
            let c = area.center();
            let cx = c.x;
            // Botón volver arriba a la izquierda.
            let back_rect = Rect::from_min_size(
                area.min + Vec2::new(theme::SIDE_PADDING, 22.0),
                Vec2::splat(40.0),
            );
            let mut back_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(back_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            if components::round_icon_button(
                &mut back_ui,
                icons::ARROW_LEFT,
                40.0,
                18.0,
                true,
                Some("Volver"),
            )
            .clicked()
            {
                self.close_detail();
                return;
            }
            let _ = width;
            if let Some(err) = error {
                icons::paint(
                    &p,
                    icons::CIRCLE_ALERT,
                    egui::pos2(cx, c.y - 76.0),
                    32.0,
                    theme::TEXT_MUTED,
                );
                p.text(
                    egui::pos2(cx, c.y - 32.0),
                    Align2::CENTER_CENTER,
                    "No se pudo cargar la ficha",
                    ty::display_bold(21.0),
                    theme::TEXT,
                );
                components::wrapped_text_centered(
                    &p,
                    &err,
                    cx,
                    c.y - 12.0,
                    ty::regular(13.5),
                    theme::TEXT_SECONDARY,
                    520.0,
                    3,
                );
                let btn_rect =
                    Rect::from_center_size(egui::pos2(cx, c.y + 58.0), Vec2::new(200.0, 38.0));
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
                    let rid = self.next_request();
                    if let Some(st) = &mut self.detail {
                        st.request_id = rid;
                        st.loading = true;
                        st.error = None;
                    }
                    self.spawn_detail(&slug, rid);
                }
            } else {
                paint::spinner(
                    &p,
                    egui::pos2(cx, c.y - 22.0),
                    15.0,
                    now,
                    theme::ACCENT,
                    2.4,
                );
                p.text(
                    egui::pos2(cx, c.y + 20.0),
                    Align2::CENTER_CENTER,
                    "Cargando ficha…",
                    ty::medium(14.0),
                    theme::TEXT_SECONDARY,
                );
                ui.ctx().request_repaint();
            }
            return;
        };

        let detail = &bundle.detail;
        let seasons = detail.seasons();
        let primary_label = st.primary_action_label(self.cfg.resume_threshold_secs);
        let continue_target = st.continue_target();
        let alt_titles = bundle.alt_titles();
        let banner = bundle.banner_url().map(|s| s.to_string());
        let cover = bundle.best_cover().to_string();
        let meta = bundle.meta.clone();
        let episodes = st.episodes.clone();
        let reset_scroll = st.scroll_reset;
        if reset_scroll {
            if let Some(st) = &mut self.detail {
                st.scroll_reset = false;
            }
        }

        let mut do_back = false;
        let do_retry = false;
        let mut do_play: Option<i32> = None;
        let mut do_favorite = false;
        let mut toggle_desc = false;
        let mut navigate_slug: Option<String> = None;
        let mut season_open_next: Option<bool> = None;
        let mut clicked_episode: Option<i32> = None;
        let mut toggle_episode: Option<i32> = None;
        let mut mark_season_action: Option<bool> = None;

        let mut scroll = ScrollArea::vertical()
            .id_salt("detail_scroll")
            .auto_shrink([false, false]);
        if reset_scroll {
            scroll = scroll.vertical_scroll_offset(0.0);
        }

        scroll.show(ui, |ui| {
            ui.set_opacity(appear);
            ui.spacing_mut().item_spacing.y = 0.0;
            let width = ui.available_width();
            let (side, cw) = Self::detail_side(width);

            // ------------------------------------------------ banner / cabecera
            let banner_h = (width * 0.27).clamp(220.0, 340.0);
            let (brect, _) = ui.allocate_exact_size(Vec2::new(width, banner_h), Sense::hover());
            {
                let p = ui.painter_at(brect);
                p.rect_filled(brect, 0, theme::SURFACE_1);
            }
            if let Some(b) = &banner {
                self.images
                    .paint(ui, &self.providers, &self.bus, b, brect, 0, 1.0);
                let p = ui.painter_at(brect);
                paint::gradient_rect(
                    &p,
                    brect,
                    true,
                    &[
                        (0.0, theme::with_alpha(theme::BG, 0.82)),
                        (0.45, theme::with_alpha(theme::BG, 0.25)),
                        (1.0, theme::with_alpha(theme::BG, 0.35)),
                    ],
                );
                paint::gradient_rect(
                    &p,
                    brect,
                    false,
                    &[
                        (0.0, theme::with_alpha(theme::BG, 0.55)),
                        (0.2, theme::with_alpha(theme::BG, 0.0)),
                        (0.55, theme::with_alpha(theme::BG, 0.0)),
                        (1.0, theme::BG),
                    ],
                );
            } else {
                // Sin banner validado: degradado sobrio con un halo cálido del acento.
                let p = ui.painter_at(brect);
                paint::gradient_rect(
                    &p,
                    brect,
                    true,
                    &[
                        (0.0, theme::SURFACE_1),
                        (0.55, theme::BG),
                        (1.0, Color32::from_rgb(0x15, 0x0E, 0x0D)),
                    ],
                );
                p.circle_filled(
                    egui::pos2(brect.right() - 180.0, brect.top() + 90.0),
                    170.0,
                    theme::with_alpha(theme::ACCENT, 0.05),
                );
                paint::gradient_rect(
                    &p,
                    brect,
                    false,
                    &[(0.0, theme::with_alpha(theme::BG, 0.0)), (1.0, theme::BG)],
                );
            }

            // Botón volver sobre el banner.
            let back_rect = Rect::from_min_size(
                egui::pos2(brect.left() + side, brect.top() + 20.0),
                Vec2::splat(40.0),
            );
            {
                let mut back_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(back_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                if components::round_icon_button(
                    &mut back_ui,
                    icons::ARROW_LEFT,
                    40.0,
                    18.0,
                    false,
                    Some("Volver"),
                )
                .clicked()
                {
                    do_back = true;
                }
            }

            // ------------------------------------------ portada + información
            let block_top = ui.cursor().top();
            let poster_w: f32 = if cw < 760.0 { 150.0 } else { 192.0 };
            let poster_h = (poster_w * 1.5).round();
            let poster_overlap = 78.0;
            let poster_rect = Rect::from_min_size(
                egui::pos2(brect.left() + side, block_top - poster_overlap),
                Vec2::new(poster_w, poster_h),
            );
            ui.painter().rect_filled(
                poster_rect.translate(Vec2::new(0.0, 10.0)).expand(5.0),
                theme::rounded(theme::R_XL),
                Color32::from_black_alpha(150),
            );
            self.images.paint(
                ui,
                &self.providers,
                &self.bus,
                &cover,
                poster_rect,
                theme::R_LG,
                1.0,
            );

            let info_w = (cw - poster_w - 36.0).max(260.0);
            ui.allocate_ui_with_layout(
                Vec2::new(width, 0.0),
                Layout::left_to_right(Align::Min),
                |ui| {
                    ui.add_space(side);
                    // Reserva para la parte de la portada que queda por debajo del banner.
                    ui.allocate_exact_size(
                        Vec2::new(poster_w, (poster_h - poster_overlap).max(0.0)),
                        Sense::hover(),
                    );
                    ui.add_space(36.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(info_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(info_w);
                            ui.add_space(8.0);
                            // Título
                            let title_size = if cw < 900.0 { 30.0 } else { 36.0 };
                            let mut tjob = egui::text::LayoutJob::simple(
                                detail.title.clone(),
                                ty::display_extrabold(title_size),
                                theme::TEXT,
                                info_w,
                            );
                            tjob.wrap.max_rows = 2;
                            tjob.wrap.overflow_character = Some('…');
                            let tgalley = ui.painter().layout_job(tjob);
                            let (trect, _) = ui.allocate_exact_size(tgalley.size(), Sense::hover());
                            ui.painter().galley(trect.min, tgalley, theme::TEXT);
                            ui.add_space(6.0);

                            // Títulos alternativos (romaji / inglés / sinónimos reales).
                            if !alt_titles.is_empty() {
                                let alt = alt_titles
                                    .iter()
                                    .take(2)
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join("  ·  ");
                                components::wrapped_text(
                                    ui.painter(),
                                    &alt,
                                    ui.cursor().min,
                                    ty::regular(13.0),
                                    theme::TEXT_SECONDARY,
                                    info_w,
                                    2,
                                );
                                let galley = ui.painter().layout(
                                    alt,
                                    ty::regular(13.0),
                                    theme::TEXT_SECONDARY,
                                    info_w,
                                );
                                let h = galley.size().y.min(38.0);
                                ui.add_space(h + 10.0);
                            } else {
                                ui.add_space(6.0);
                            }

                            // Línea de metadatos reales.
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                                let mut parts: Vec<String> = Vec::new();
                                if let Some(y) = detail.year {
                                    parts.push(y.to_string());
                                }
                                if !detail.kind.is_empty() {
                                    parts.push(detail.kind.clone());
                                }
                                if !detail.status.is_empty() {
                                    parts.push(detail.status.clone());
                                }
                                if let Some(meta) = &meta {
                                    if let Some(dur) = meta.duration {
                                        parts.push(format!("{dur} min"));
                                    }
                                    if episodes.is_empty() {
                                        if let Some(eps) = meta.episodes {
                                            parts.push(components::episodes_count_label(eps));
                                        }
                                    }
                                }
                                let has_rating = detail.rating.filter(|r| *r > 0.0).is_some();
                                let count = parts.len();
                                for (i, part) in parts.into_iter().enumerate() {
                                    ui.label(
                                        egui::RichText::new(part)
                                            .font(ty::medium(13.5))
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    if i + 1 < count || has_rating {
                                        ui.label(
                                            egui::RichText::new("·")
                                                .font(ty::regular(13.5))
                                                .color(theme::TEXT_MUTED),
                                        );
                                    }
                                }
                                if let Some(rating) = detail.rating.filter(|r| *r > 0.0) {
                                    icons::paint(
                                        ui.painter(),
                                        icons::STAR,
                                        ui.cursor().min + Vec2::new(7.0, 10.0),
                                        14.0,
                                        theme::ACCENT,
                                    );
                                    ui.add_space(18.0);
                                    ui.label(
                                        egui::RichText::new(format!("{rating:.1}"))
                                            .font(ty::semibold(13.5))
                                            .color(theme::TEXT),
                                    );
                                }
                            });
                            if let Some(meta) = &meta {
                                if !meta.studios.is_empty() {
                                    ui.add_space(4.0);
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Estudio: {}",
                                            meta.studios
                                                .iter()
                                                .take(2)
                                                .cloned()
                                                .collect::<Vec<_>>()
                                                .join(", ")
                                        ))
                                        .font(ty::regular(12.5))
                                        .color(theme::TEXT_MUTED),
                                    );
                                }
                            }
                            ui.add_space(12.0);

                            // Géneros (etiquetas discretas).
                            if !detail.genres.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                    for g in detail.genres.iter().take(7) {
                                        components::chip(ui, g);
                                    }
                                });
                                ui.add_space(16.0);
                            }

                            // Acciones principales.
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                let enabled = !episodes.is_empty();
                                if Button::primary(&primary_label)
                                    .icon(icons::PLAY)
                                    .height(44.0)
                                    .min_width(170.0)
                                    .enabled(enabled)
                                    .show(ui)
                                    .clicked()
                                {
                                    do_play = continue_target;
                                }
                                let (fav_label, fav_icon) = if favorite {
                                    ("Guardado", icons::BOOKMARK_CHECK)
                                } else {
                                    ("Guardar en Mi lista", icons::BOOKMARK_PLUS)
                                };
                                if Button::secondary(fav_label)
                                    .icon(fav_icon)
                                    .height(44.0)
                                    .show(ui)
                                    .clicked()
                                {
                                    do_favorite = true;
                                }
                            });
                            ui.add_space(18.0);

                            // Sinopsis (español de AnimeAV1; nada inventado).
                            let synopsis = detail.synopsis.trim();
                            if !synopsis.is_empty() {
                                if let Some(toggled) =
                                    synopsis_block(ui, synopsis, info_w, desc_expanded)
                                {
                                    toggle_desc = toggled;
                                }
                                ui.add_space(10.0);
                            }
                        },
                    );
                },
            );
            ui.add_space(14.0);

            // --------------------------------------------- cabecera episodios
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
                            let (hrect, _) =
                                ui.allocate_exact_size(Vec2::new(cw, 40.0), Sense::hover());
                            ui.painter().text(
                                egui::pos2(hrect.left(), hrect.center().y),
                                Align2::LEFT_CENTER,
                                "Episodios",
                                ty::display_bold(21.0),
                                theme::TEXT,
                            );
                            let count_text = match episodes.len() {
                                0 => "Sin episodios disponibles".to_string(),
                                1 => "1 episodio".to_string(),
                                n => format!("{n} episodios"),
                            };
                            if let Some(max_n) = episodes.last().map(|e| e.number) {
                                let _ = max_n;
                            }
                            ui.painter().text(
                                egui::pos2(hrect.left() + 118.0, hrect.center().y + 1.0),
                                Align2::LEFT_CENTER,
                                count_text,
                                ty::regular(12.5),
                                theme::TEXT_MUTED,
                            );
                            // Acciones a la derecha: selector de temporada (solo si hay
                            // secuelas/precuelas reales) y marcar/desmarcar toda la temporada.
                            if seasons.len() > 1 || !episodes.is_empty() {
                                let mut child = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(hrect)
                                        .layout(Layout::right_to_left(Align::Center)),
                                );
                                if seasons.len() > 1 {
                                    let current = seasons
                                        .iter()
                                        .find(|s| s.slug == detail.slug)
                                        .cloned()
                                        .unwrap_or_else(|| seasons[0].clone());
                                    let short = truncate_chars(&current.title, 30);
                                    let resp = season_field(&mut child, &short, season_open);
                                    if resp.clicked() {
                                        season_open_next = Some(!season_open);
                                    }
                                    if season_open {
                                        let pop = components::popover(
                                            ui,
                                            egui::Id::unique("season_popup"),
                                            resp.rect,
                                            340.0,
                                            true,
                                            |ui| {
                                                let mut picked: Option<String> = None;
                                                ScrollArea::vertical()
                                                    .max_height(300.0)
                                                    .auto_shrink([false, true])
                                                    .show(ui, |ui| {
                                                        for s in &seasons {
                                                            let selected = s.slug == detail.slug;
                                                            let tag = match &s.relation {
                                                                None => "Actual".to_string(),
                                                                Some(r) => r.clone(),
                                                            };
                                                            let label = format!(
                                                                "{}  ·  {}",
                                                                truncate_chars(&s.title, 34),
                                                                tag
                                                            );
                                                            if components::menu_item(
                                                                ui, &label, selected, None,
                                                            ) {
                                                                picked = Some(s.slug.clone());
                                                            }
                                                        }
                                                    });
                                                picked
                                            },
                                        );
                                        let inside = pop.response.contains_pointer();
                                        if let Some(s) = pop.inner {
                                            navigate_slug = Some(s);
                                            season_open_next = Some(false);
                                        } else if ui.input(|i| i.pointer.any_click())
                                            && !inside
                                            && !ui
                                                .input(|i| i.pointer.interact_pos())
                                                .map(|p| resp.rect.contains(p))
                                                .unwrap_or(false)
                                        {
                                            season_open_next = Some(false);
                                        }
                                    }
                                    child.add_space(10.0);
                                }
                                if !episodes.is_empty() {
                                    let all_watched = episodes.iter().all(|e| {
                                        progress
                                            .get(&e.number)
                                            .map(|p| p.watched)
                                            .unwrap_or(false)
                                    });
                                    let (label, icon, tip) = if all_watched {
                                        (
                                            "Desmarcar temporada",
                                            icons::CIRCLE,
                                            "Quita la marca de visto a todos los episodios de esta temporada",
                                        )
                                    } else {
                                        (
                                            "Marcar temporada como vista",
                                            icons::CHECK,
                                            "Marca todos los episodios de esta temporada como vistos",
                                        )
                                    };
                                    if Button::secondary(label)
                                        .icon(icon)
                                        .height(34.0)
                                        .tooltip(tip)
                                        .show(&mut child)
                                        .clicked()
                                    {
                                        mark_season_action = Some(!all_watched);
                                    }
                                }
                            }
                            ui.add_space(8.0);
                        },
                    );
                },
            );

            // ------------------------------------------------ lista episodios
            if episodes.is_empty() {
                let (r, _) = ui.allocate_exact_size(Vec2::new(width, 90.0), Sense::hover());
                ui.painter().text(
                    egui::pos2(r.center().x, r.center().y),
                    Align2::CENTER_CENTER,
                    "Este título no tiene episodios disponibles en el proveedor.",
                    ty::regular(13.5),
                    theme::TEXT_SECONDARY,
                );
            } else {
                // Reserva el alto total de la lista y pinta solo las filas visibles.
                let total_h = episodes.len() as f32 * EP_ROW_H;
                let row_start = ui.cursor().top();
                let (_, _) = ui.allocate_exact_size(Vec2::new(width, total_h), Sense::hover());
                let list_top = row_start;
                let clip = ui.clip_rect();
                let visible_top = clip.top().max(list_top);
                let visible_bottom = clip.bottom().min(list_top + total_h);
                if visible_bottom > visible_top {
                    let first = (((visible_top - list_top) / EP_ROW_H).floor() as isize - 1).max(0)
                        as usize;
                    let last = (((visible_bottom - list_top) / EP_ROW_H).ceil() as usize + 1)
                        .min(episodes.len());
                    let reduced = self.cfg.reduced_motion;
                    for (idx, ep) in episodes
                        .iter()
                        .enumerate()
                        .skip(first)
                        .take(last.saturating_sub(first))
                    {
                        let row_rect = Rect::from_min_size(
                            egui::pos2(brect.left() + side, list_top + idx as f32 * EP_ROW_H),
                            Vec2::new(cw, EP_ROW_H - 6.0),
                        );
                        let (play, toggle) = render_episode_row(
                            ui,
                            row_rect,
                            detail.id,
                            ep,
                            progress.get(&ep.number),
                            reduced,
                            &mut self.images,
                            &self.providers,
                            &self.bus,
                            now,
                        );
                        if play {
                            clicked_episode = Some(ep.number);
                        }
                        if toggle {
                            toggle_episode = Some(ep.number);
                        }
                    }
                }
                ui.add_space(24.0);
            }
        });

        // -------------------------------------------- aplicar acciones tras pintar
        if let Some(open) = season_open_next {
            if let Some(st) = &mut self.detail {
                st.season_open = open;
            }
        }
        if toggle_desc {
            if let Some(st) = &mut self.detail {
                st.desc_expanded = !st.desc_expanded;
            }
        }
        if do_retry {
            let rid = self.next_request();
            if let Some(st) = &mut self.detail {
                st.request_id = rid;
                st.loading = true;
                st.error = None;
            }
            self.spawn_detail(&slug, rid);
        }
        if let Some(s) = navigate_slug {
            self.open_detail(&s);
            return;
        }
        if do_back {
            self.close_detail();
            return;
        }
        if do_favorite {
            self.toggle_favorite();
        }
        if let Some(ep) = toggle_episode {
            self.toggle_detail_episode_watched(ep);
        }
        if let Some(watched) = mark_season_action {
            self.set_detail_season_watched(watched);
        }
        if let Some(ep) = clicked_episode.or(do_play) {
            self.play_from_detail(ep);
        }
        let _ = now;
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    let count = s.chars().count();
    if count <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Bloque de sinopsis con "Leer más / Mostrar menos" si supera 4 líneas.
/// Devuelve `Some(true)` si el usuario pulsó el botón para alternar.
fn synopsis_block(ui: &mut Ui, text: &str, width: f32, expanded: bool) -> Option<bool> {
    let font = ty::regular(14.0);
    let full_job =
        egui::text::LayoutJob::simple(text.to_owned(), font.clone(), theme::TEXT_SECONDARY, width);
    let full = ui.painter().layout_job(full_job);
    let max_rows = 4;
    let long = full.rows.len() > max_rows;
    let galley = if long && !expanded {
        components::clamped_text_galley(
            ui.painter(),
            text,
            font,
            theme::TEXT_SECONDARY,
            width,
            max_rows,
        )
        .0
    } else {
        full
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, galley.size().y), Sense::hover());
    ui.painter().galley(rect.min, galley, theme::TEXT_SECONDARY);
    if long {
        ui.add_space(2.0);
        let label = if expanded {
            "Mostrar menos"
        } else {
            "Leer más"
        };
        let icon = if expanded {
            icons::CHEVRON_UP
        } else {
            icons::CHEVRON_DOWN
        };
        if Button::ghost(label)
            .icon_after(icon)
            .height(30.0)
            .show(ui)
            .clicked()
        {
            return Some(true);
        }
    }
    None
}

fn season_field(ui: &mut Ui, current: &str, open: bool) -> egui::Response {
    let reduced = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::unique("reduced_motion")))
        .unwrap_or(false);
    let text = format!("Temporada: {current}");
    let font = ty::medium(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), theme::TEXT);
    let w = (galley.size().x + 36.0).max(120.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hov = animations::hover_factor(ui, resp.id.with("sf-h"), resp.hovered() || open, reduced);
    let p = ui.painter();
    p.rect_filled(
        rect,
        theme::rounded(theme::R_MD),
        theme::mix(theme::SURFACE_1, theme::SURFACE_2, hov),
    );
    p.rect_stroke(
        rect,
        theme::rounded(theme::R_MD),
        Stroke::new(1.0, theme::mix(theme::LINE, theme::LINE_STRONG, hov)),
        egui::StrokeKind::Inside,
    );
    let fg = theme::mix(theme::TEXT_SECONDARY, theme::TEXT, hov.max(0.6));
    let g = ui.painter().layout_no_wrap(text, font, fg);
    let gh = g.size().y;
    ui.painter().galley(
        egui::pos2(rect.left() + 12.0, rect.center().y - gh * 0.5),
        g,
        fg,
    );
    icons::paint(
        ui.painter(),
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

/// Dibuja una fila de episodio y devuelve `(reproducir, alternar_visto)` según lo pulsado:
/// el cuerpo de la fila reproduce el episodio y el botón circular de la derecha marca o
/// desmarca el episodio como visto.
#[allow(clippy::too_many_arguments)]
fn render_episode_row(
    ui: &mut Ui,
    rect: Rect,
    anime_id: i64,
    ep: &EpisodeRef,
    prog: Option<&EpisodeProgressRow>,
    reduced: bool,
    images: &mut crate::services::images::ImageManager,
    providers: &crate::providers::ProviderHub,
    bus: &crate::core::events::EventBus,
    now: f64,
) -> (bool, bool) {
    let _ = now;
    let watched = prog.map(|p| p.watched).unwrap_or(false);
    let id = egui::Id::unique(("ep_row", anime_id, ep.number));
    let resp = ui.interact(rect, id, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    // Botón propio (creado después de la fila, por tanto encima en el hit-test) para
    // marcar/desmarcar el episodio como visto sin iniciar la reproducción.
    let right_c = egui::pos2(rect.right() - 30.0, rect.center().y);
    let toggle_rect = Rect::from_center_size(right_c, Vec2::splat(36.0));
    let toggle_id = egui::Id::unique(("ep_watch", anime_id, ep.number));
    let toggle_resp = ui
        .interact(toggle_rect, toggle_id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let toggle_hot = toggle_resp.hovered() || toggle_resp.has_focus();
    let row_hot = resp.hovered() && !toggle_resp.hovered();
    let hover = animations::hover_factor(ui, id.with("h"), row_hot, reduced);
    let thov = animations::hover_factor(ui, toggle_id.with("h"), toggle_hot, reduced);
    let painter = ui.painter().clone();
    if hover > 0.01 {
        painter.rect_filled(
            rect,
            theme::rounded(theme::R_LG),
            theme::with_alpha(theme::SURFACE_2, 0.92 * hover),
        );
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect,
            theme::rounded(theme::R_LG),
            Stroke::new(1.5, theme::ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    let thumb_rect = Rect::from_min_size(
        rect.min + Vec2::new(12.0, (rect.height() - EP_THUMB_H) * 0.5),
        Vec2::new(EP_THUMB_W, EP_THUMB_H),
    );
    let thumb_url = if ep.thumbnail.is_empty() {
        format!(
            "https://cdn.animeav1.com/screenshots/{anime_id}/{}.jpg",
            ep.number
        )
    } else {
        ep.thumbnail.clone()
    };
    let zoom = 1.0 + 0.02 * hover;
    let scaled = Rect::from_center_size(thumb_rect.center(), thumb_rect.size() * zoom);
    images.paint(ui, providers, bus, &thumb_url, scaled, theme::R_MD, 1.0);

    let text_x = thumb_rect.right() + 16.0;
    let cy = rect.center().y;
    let progress_frac = prog.and_then(|p| {
        if !p.watched && p.duration > 0.0 && p.position > 0.0 {
            Some((p.position / p.duration).clamp(0.0, 1.0) as f32)
        } else {
            None
        }
    });
    // Título: "Episodio N" + título real si existe.
    let mut title = format!("Episodio {}", ep.number);
    if let Some(t) = ep
        .title
        .as_ref()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
    {
        if !t.eq_ignore_ascii_case(&title) {
            title = format!("Episodio {} · {}", ep.number, t);
        }
    }
    let max_title_w = (rect.right() - text_x - 56.0).max(120.0);
    let mut tjob = egui::text::LayoutJob::simple(
        title,
        ty::semibold(14.5),
        theme::mix(theme::TEXT, Color32::WHITE, hover * 0.5),
        max_title_w,
    );
    tjob.wrap.max_rows = 1;
    tjob.wrap.overflow_character = Some('…');
    let tgalley = painter.layout_job(tjob);
    let th = tgalley.size().y;
    let has_second =
        watched || progress_frac.is_some() || prog.map(|p| p.duration > 0.0).unwrap_or(false);
    let block_h = th
        + if has_second {
            8.0 + 18.0 + if progress_frac.is_some() { 10.0 } else { 0.0 }
        } else {
            0.0
        };
    let mut y = cy - block_h * 0.5;
    painter.galley(egui::pos2(text_x, y), tgalley, theme::TEXT);
    y += th + 8.0;

    if watched {
        icons::paint(
            &painter,
            icons::CIRCLE_CHECK,
            egui::pos2(text_x + 8.0, y + 9.0),
            16.0,
            theme::SUCCESS,
        );
        painter.text(
            egui::pos2(text_x + 22.0, y + 9.0),
            Align2::LEFT_CENTER,
            "Visto",
            ty::medium(12.5),
            theme::SUCCESS,
        );
    } else if let Some(p) = prog {
        if let Some(frac) = progress_frac {
            let pos = components::format_time(p.position);
            let dur = if p.duration > 0.0 {
                format!(" / {}", components::format_time(p.duration))
            } else {
                String::new()
            };
            painter.text(
                egui::pos2(text_x, y + 9.0),
                Align2::LEFT_CENTER,
                format!("{pos}{dur}"),
                ty::regular(12.5),
                theme::TEXT_SECONDARY,
            );
            let bar = Rect::from_min_size(
                egui::pos2(text_x, y + 25.0),
                Vec2::new(210.0_f32.min(max_title_w * 0.5), 3.0),
            );
            components::progress_bar(
                &painter,
                bar,
                frac,
                theme::with_alpha(theme::TEXT, 0.14),
                theme::ACCENT,
            );
        } else if p.duration > 0.0 {
            painter.text(
                egui::pos2(text_x, y + 9.0),
                Align2::LEFT_CENTER,
                components::format_time(p.duration),
                ty::regular(12.5),
                theme::TEXT_SECONDARY,
            );
        }
    }

    // Botón derecho: marcar/desmarcar como visto (verde si está visto, círculo tenue si no).
    if toggle_hot {
        painter.circle_filled(
            right_c,
            16.0,
            theme::with_alpha(
                if watched { theme::SUCCESS } else { theme::TEXT },
                0.12 * thov,
            ),
        );
    }
    if toggle_resp.has_focus() {
        painter.circle_stroke(right_c, 17.0, Stroke::new(1.5, theme::ACCENT));
    }
    if watched {
        icons::paint(
            &painter,
            icons::CIRCLE_CHECK,
            right_c,
            21.0,
            theme::mix(theme::SUCCESS, Color32::WHITE, thov * 0.35),
        );
    } else {
        let a = 0.42 + 0.5 * thov.max(if row_hot { 0.35 * hover } else { 0.0 });
        icons::paint(
            &painter,
            icons::CIRCLE,
            right_c,
            21.0,
            theme::with_alpha(theme::TEXT_SECONDARY, a),
        );
    }
    let tooltip = if watched {
        "Marcar como no visto"
    } else {
        "Marcar como visto"
    };
    let toggle_clicked = toggle_resp.on_hover_text(tooltip).clicked();

    // Affordance de reproducción sobre la miniatura al pasar el cursor por la fila.
    if hover > 0.02 {
        let c = thumb_rect.center();
        painter.circle_filled(c, 18.0, Color32::from_black_alpha((165.0 * hover) as u8));
        icons::paint(
            &painter,
            icons::PLAY,
            c,
            17.0,
            theme::with_alpha(Color32::WHITE, hover),
        );
    }
    (resp.clicked(), toggle_clicked)
}
