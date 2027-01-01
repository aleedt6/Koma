//! Mi lista: Guardados (favoritos), En progreso y Finalizados, todo desde SQLite.

use crate::app::{App, MyTab, ToastKind};
use crate::database::ContinueItem;
use crate::ui::animations::{self, Anim, Easing};
use crate::ui::components::{self, Button, CardEnv};
use crate::ui::{icons, theme, typography as ty};
use egui::{Align, Align2, Color32, CursorIcon, Id, Layout, Rect, ScrollArea, Sense, Ui, Vec2};

const MIN_CARD: f32 = 168.0;
const GAP_X: f32 = 20.0;
const GAP_Y: f32 = 24.0;

impl App {
    pub fn view_mylist(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        let reduced = self.cfg.reduced_motion;
        let appear =
            animations::screen_appear(ui, egui::Id::unique(("screen_anim", "mylist")), reduced);
        if self.mylist.dirty {
            self.refresh_mylist();
        }
        let active_tab = self.mylist.tab.unwrap_or(MyTab::Saved);
        let width = ui.available_width();
        let side = if width > theme::CONTENT_MAX_WIDTH + 2.0 * theme::SIDE_PADDING {
            (width - theme::CONTENT_MAX_WIDTH) * 0.5
        } else {
            theme::SIDE_PADDING
        };
        let cw = (width - 2.0 * side).max(240.0);

        ui.set_opacity(appear);
        let mut select_tab: Option<MyTab> = None;
        let mut go_explore = false;
        let mut tab_rects: Vec<(MyTab, Rect)> = Vec::new();

        // ------------------------------------------------------- cabecera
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
                        ui.add_space(24.0);
                        let (r, _) = ui.allocate_exact_size(Vec2::new(cw, 36.0), Sense::hover());
                        ui.painter().text(
                            egui::pos2(r.left(), r.center().y),
                            Align2::LEFT_CENTER,
                            "Mi lista",
                            ty::display_bold(26.0),
                            theme::TEXT,
                        );
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for (tab, count) in [
                                (MyTab::Saved, self.mylist.favorites.len()),
                                (MyTab::InProgress, self.mylist.in_progress.len()),
                                (MyTab::Finished, self.mylist.finished.len()),
                            ] {
                                let label = format!("{}  {}", tab.label(), count);
                                let galley = ui.painter().layout_no_wrap(
                                    label.clone(),
                                    ty::medium(13.5),
                                    theme::TEXT,
                                );
                                let w = galley.size().x + 24.0;
                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::new(w, 38.0), Sense::click());
                                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                                let active = tab == active_tab;
                                let hov = animations::hover_factor(
                                    ui,
                                    resp.id.with("mt"),
                                    resp.hovered(),
                                    reduced,
                                );
                                let fg = if active {
                                    theme::TEXT
                                } else {
                                    theme::mix(theme::TEXT_SECONDARY, theme::TEXT, hov)
                                };
                                let g = ui.painter().layout_no_wrap(label, ty::medium(13.5), fg);
                                let gh = g.size().y;
                                ui.painter().galley(
                                    egui::pos2(
                                        rect.center().x - g.size().x * 0.5,
                                        rect.center().y - gh * 0.5,
                                    ),
                                    g,
                                    fg,
                                );
                                if hov > 0.01 && !active {
                                    ui.painter().rect_filled(
                                        rect.shrink2(Vec2::new(0.0, 6.0)),
                                        theme::rounded(theme::R_SM),
                                        theme::with_alpha(theme::TEXT, 0.05 * hov),
                                    );
                                }
                                tab_rects.push((tab, rect));
                                if resp.clicked() && !active {
                                    select_tab = Some(tab);
                                }
                            }
                        });
                        // Indicador animado de pestaña activa.
                        if let Some((_, rect)) =
                            tab_rects.iter().find(|(t, _)| *t == active_tab).copied()
                        {
                            let key_x = Id::unique("mylist_tab_x");
                            let key_w = Id::unique("mylist_tab_w");
                            let mut ax = ui
                                .ctx()
                                .data(|d| d.get_temp::<Anim>(key_x))
                                .unwrap_or_else(|| Anim::new(rect.left() + 10.0));
                            let mut aw = ui
                                .ctx()
                                .data(|d| d.get_temp::<Anim>(key_w))
                                .unwrap_or_else(|| Anim::new(rect.width() - 20.0));
                            ax.animate_to(
                                rect.left() + 10.0,
                                now,
                                animations::D_INDICATOR,
                                Easing::EaseOut,
                                reduced,
                            );
                            aw.animate_to(
                                rect.width() - 20.0,
                                now,
                                animations::D_INDICATOR,
                                Easing::EaseOut,
                                reduced,
                            );
                            let x = ax.update(now);
                            let w = aw.update(now);
                            if ax.active || aw.active {
                                ui.ctx().request_repaint();
                            }
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    egui::pos2(x, rect.bottom() + 1.0),
                                    Vec2::new(w.max(4.0), 2.0),
                                ),
                                theme::rounded(1),
                                theme::ACCENT,
                            );
                            ui.ctx().data_mut(|d| d.insert_temp(key_x, ax));
                            ui.ctx().data_mut(|d| d.insert_temp(key_w, aw));
                        }
                        ui.add_space(10.0);
                    },
                );
            },
        );

        // ------------------------------------------------------- contenido
        match active_tab {
            MyTab::Saved => {
                let favorites = self.mylist.favorites.clone();
                if favorites.is_empty() {
                    self.mylist_empty(
                        ui,
                        icons::BOOKMARK,
                        "Tu lista está vacía",
                        "Guarda animes desde su ficha y los encontrarás aquí.",
                        &mut go_explore,
                    );
                } else {
                    let (cols, card_w) = grid_metrics(cw);
                    let poster_h = (card_w * 1.5).round();
                    let card_h = poster_h + 10.0 + 40.0 + 18.0;
                    let row_h = card_h + GAP_Y;
                    let rows = favorites.len().div_ceil(cols);
                    let mut open_slug: Option<String> = None;
                    let mut removed: Option<(i64, String)> = None;
                    ScrollArea::vertical()
                        .id_salt("mylist_saved")
                        .auto_shrink([false, false])
                        .show_rows(ui, row_h, rows, |ui, range| {
                            let mut env = CardEnv {
                                images: &mut self.images,
                                providers: &self.providers,
                                bus: &self.bus,
                                reduced_motion: reduced,
                                now,
                            };
                            for row in range {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(width, row_h),
                                    Layout::left_to_right(Align::Min),
                                    |ui| {
                                        ui.add_space(side);
                                        ui.spacing_mut().item_spacing.x = GAP_X;
                                        for col in 0..cols {
                                            let idx = row * cols + col;
                                            let Some(fav) = favorites.get(idx) else {
                                                break;
                                            };
                                            let meta = match fav.year {
                                                Some(y) => format!("{}  ·  {y}", fav.kind),
                                                None => fav.kind.clone(),
                                            };
                                            let resp = components::poster_card(
                                                ui, &mut env, &fav.title, &fav.cover, &meta, card_w,
                                            );
                                            if resp.clicked() {
                                                open_slug = Some(fav.slug.clone());
                                            }
                                            // Botón "quitar" visible al pasar el cursor por la tarjeta.
                                            if resp.hovered() || resp.has_focus() {
                                                let poster = Rect::from_min_size(
                                                    resp.rect.min,
                                                    Vec2::new(card_w, poster_h),
                                                );
                                                let btn_rect = Rect::from_min_size(
                                                    egui::pos2(
                                                        poster.right() - 36.0,
                                                        poster.top() + 8.0,
                                                    ),
                                                    Vec2::splat(28.0),
                                                );
                                                let bid =
                                                    ui.scope_id().with(("rm_fav", fav.anime_id));
                                                let bresp =
                                                    ui.interact(btn_rect, bid, Sense::click());
                                                let bresp =
                                                    bresp.on_hover_cursor(CursorIcon::PointingHand);
                                                if bresp.hovered() {
                                                    ui.ctx()
                                                        .set_cursor_icon(CursorIcon::PointingHand);
                                                }
                                                let hb = animations::hover_factor(
                                                    ui,
                                                    bid.with("h"),
                                                    bresp.hovered(),
                                                    reduced,
                                                );
                                                ui.painter().circle_filled(
                                                    btn_rect.center(),
                                                    14.0,
                                                    theme::mix(
                                                        Color32::from_black_alpha(170),
                                                        theme::DANGER,
                                                        hb * 0.85,
                                                    ),
                                                );
                                                icons::paint(
                                                    ui.painter(),
                                                    icons::TRASH,
                                                    btn_rect.center(),
                                                    14.0,
                                                    theme::mix(theme::TEXT, Color32::WHITE, hb),
                                                );
                                                if bresp
                                                    .on_hover_text("Quitar de Mi lista")
                                                    .clicked()
                                                {
                                                    removed =
                                                        Some((fav.anime_id, fav.title.clone()));
                                                }
                                            }
                                        }
                                    },
                                );
                            }
                        });
                    if let Some((id, title)) = removed {
                        match self.db.remove_favorite(id) {
                            Ok(()) => {
                                self.mylist.dirty = true;
                                self.toast(
                                    format!("«{title}» quitado de Mi lista"),
                                    ToastKind::Info,
                                );
                            }
                            Err(e) => {
                                self.toast(format!("No se pudo quitar: {e}"), ToastKind::Error)
                            }
                        }
                    } else if let Some(slug) = open_slug {
                        self.open_detail(&slug);
                    }
                }
            }
            MyTab::InProgress => {
                let items = self.mylist.in_progress.clone();
                if items.is_empty() {
                    self.mylist_empty(
                        ui,
                        icons::HISTORY,
                        "Nada en progreso",
                        "Los episodios que empieces aparecerán aquí para continuar donde los dejaste.",
                        &mut go_explore,
                    );
                } else {
                    let cont: std::collections::HashMap<i64, ContinueItem> = self
                        .mylist
                        .continue_items
                        .iter()
                        .map(|c| (c.state.anime_id, c.clone()))
                        .collect();
                    let mut open_slug: Option<String> = None;
                    let mut removed_ep: Option<(i64, String)> = None;
                    let (cols, card_w) = grid_metrics(cw);
                    let poster_h = (card_w * 1.5).round();
                    let card_h = poster_h + 10.0 + 40.0 + 18.0;
                    let row_h = card_h + GAP_Y;
                    let rows = items.len().div_ceil(cols);
                    ScrollArea::vertical()
                        .id_salt("mylist_progress")
                        .auto_shrink([false, false])
                        .show_rows(ui, row_h, rows, |ui, range| {
                            let mut env = CardEnv {
                                images: &mut self.images,
                                providers: &self.providers,
                                bus: &self.bus,
                                reduced_motion: reduced,
                                now,
                            };
                            for row in range {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(width, row_h),
                                    Layout::left_to_right(Align::Min),
                                    |ui| {
                                        ui.add_space(side);
                                        ui.spacing_mut().item_spacing.x = GAP_X;
                                        for col in 0..cols {
                                            let idx = row * cols + col;
                                            let Some(st) = items.get(idx) else {
                                                break;
                                            };
                                            let meta = match st.last_episode {
                                                Some(ep) => {
                                                    format!("Episodio {ep}  ·  {}", st.kind)
                                                }
                                                None => st.kind.clone(),
                                            };
                                            let resp = components::poster_card(
                                                ui, &mut env, &st.title, &st.cover, &meta, card_w,
                                            );
                                            // Barra de progreso real del último episodio.
                                            if let Some(c) = cont.get(&st.anime_id) {
                                                if c.duration > 0.0 {
                                                    let poster = Rect::from_min_size(
                                                        resp.rect.min,
                                                        Vec2::new(card_w, poster_h),
                                                    );
                                                    let bar = Rect::from_min_size(
                                                        egui::pos2(
                                                            poster.left() + 10.0,
                                                            poster.bottom() - 10.0,
                                                        ),
                                                        Vec2::new(poster.width() - 20.0, 3.0),
                                                    );
                                                    components::progress_bar(
                                                        ui.painter(),
                                                        bar,
                                                        (c.position / c.duration) as f32,
                                                        theme::with_alpha(Color32::WHITE, 0.28),
                                                        theme::ACCENT,
                                                    );
                                                }
                                            }
                                            // Quitar de «En progreso»: borra el progreso del anime.
                                            if hover_trash_button(
                                                ui,
                                                &resp,
                                                Rect::from_min_size(
                                                    resp.rect.min,
                                                    Vec2::new(card_w, poster_h),
                                                ),
                                                true,
                                                ("rm_prog", st.anime_id),
                                                "Quitar de En progreso",
                                                reduced,
                                            ) {
                                                removed_ep = Some((st.anime_id, st.title.clone()));
                                            }
                                            if resp.clicked() {
                                                open_slug = Some(st.slug.clone());
                                            }
                                        }
                                    },
                                );
                            }
                        });
                    if let Some((id, title)) = removed_ep {
                        match self.db.remove_anime_progress(id) {
                            Ok(()) => {
                                self.mylist.dirty = true;
                                self.toast(
                                    format!("«{title}» quitado de En progreso"),
                                    ToastKind::Info,
                                );
                            }
                            Err(e) => {
                                self.toast(format!("No se pudo quitar: {e}"), ToastKind::Error)
                            }
                        }
                    } else if let Some(slug) = open_slug {
                        self.open_detail(&slug);
                    }
                }
            }
            MyTab::Finished => {
                let items = self.mylist.finished.clone();
                if items.is_empty() {
                    self.mylist_empty(
                        ui,
                        icons::CIRCLE_CHECK,
                        "Aún no has terminado ningún anime",
                        "Cuando veas el último episodio de un anime aparecerá aquí.",
                        &mut go_explore,
                    );
                } else {
                    let mut open_slug: Option<String> = None;
                    let mut removed_fin: Option<(i64, String)> = None;
                    let (cols, card_w) = grid_metrics(cw);
                    let poster_h = (card_w * 1.5).round();
                    let card_h = poster_h + 10.0 + 40.0 + 18.0;
                    let row_h = card_h + GAP_Y;
                    let rows = items.len().div_ceil(cols);
                    ScrollArea::vertical()
                        .id_salt("mylist_finished")
                        .auto_shrink([false, false])
                        .show_rows(ui, row_h, rows, |ui, range| {
                            let mut env = CardEnv {
                                images: &mut self.images,
                                providers: &self.providers,
                                bus: &self.bus,
                                reduced_motion: reduced,
                                now,
                            };
                            for row in range {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(width, row_h),
                                    Layout::left_to_right(Align::Min),
                                    |ui| {
                                        ui.add_space(side);
                                        ui.spacing_mut().item_spacing.x = GAP_X;
                                        for col in 0..cols {
                                            let idx = row * cols + col;
                                            let Some(st) = items.get(idx) else {
                                                break;
                                            };
                                            let meta = if st.episode_count > 0 {
                                                format!(
                                                    "{}  ·  {}",
                                                    components::episodes_count_label(
                                                        st.episode_count
                                                    ),
                                                    st.kind
                                                )
                                            } else {
                                                st.kind.clone()
                                            };
                                            let resp = components::poster_card(
                                                ui, &mut env, &st.title, &st.cover, &meta, card_w,
                                            );
                                            // Indicador de finalizado sobre la portada.
                                            let poster = Rect::from_min_size(
                                                resp.rect.min,
                                                Vec2::new(card_w, poster_h),
                                            );
                                            let c = egui::pos2(
                                                poster.right() - 24.0,
                                                poster.top() + 24.0,
                                            );
                                            ui.painter().circle_filled(
                                                c,
                                                14.0,
                                                Color32::from_rgba_unmultiplied(8, 8, 10, 215),
                                            );
                                            icons::paint(
                                                ui.painter(),
                                                icons::CIRCLE_CHECK,
                                                c,
                                                21.0,
                                                theme::SUCCESS,
                                            );
                                            // Quitar de «Finalizados» (esquina opuesta al
                                            // indicador de finalizado para no solaparse).
                                            if hover_trash_button(
                                                ui,
                                                &resp,
                                                poster,
                                                false,
                                                ("rm_fin", st.anime_id),
                                                "Quitar de Finalizados",
                                                reduced,
                                            ) {
                                                removed_fin = Some((st.anime_id, st.title.clone()));
                                            }
                                            if resp.clicked() {
                                                open_slug = Some(st.slug.clone());
                                            }
                                        }
                                    },
                                );
                            }
                        });
                    if let Some((id, title)) = removed_fin {
                        match self.db.remove_anime_progress(id) {
                            Ok(()) => {
                                self.mylist.dirty = true;
                                self.toast(
                                    format!("«{title}» quitado de Finalizados"),
                                    ToastKind::Info,
                                );
                            }
                            Err(e) => {
                                self.toast(format!("No se pudo quitar: {e}"), ToastKind::Error)
                            }
                        }
                    } else if let Some(slug) = open_slug {
                        self.open_detail(&slug);
                    }
                }
            }
        }

        if let Some(t) = select_tab {
            self.mylist.tab = Some(t);
            self.ctx.request_repaint();
        }
        if go_explore {
            self.go_tab(crate::app::Tab::Explore);
        }
    }

    fn mylist_empty(
        &mut self,
        ui: &mut Ui,
        icon: &str,
        title: &str,
        desc: &str,
        go_explore: &mut bool,
    ) {
        let area = ui.available_rect_before_wrap();
        let p = ui.painter_at(area);
        let c = area.center();
        let cx = c.x;
        let cy = c.y - 30.0;
        icons::paint(&p, icon, egui::pos2(cx, cy - 52.0), 32.0, theme::TEXT_MUTED);
        p.text(
            egui::pos2(cx, cy - 6.0),
            Align2::CENTER_CENTER,
            title,
            ty::display_bold(21.0),
            theme::TEXT,
        );
        components::wrapped_text_centered(
            &p,
            desc,
            cx,
            cy + 14.0,
            ty::regular(13.5),
            theme::TEXT_SECONDARY,
            520.0,
            2,
        );
        // Contenedor centrado: el botón conserva su ancho natural, pero su centro cae
        // exactamente en `cx` (antes quedaba desplazado a la izquierda).
        let btn_rect = Rect::from_center_size(egui::pos2(cx, cy + 82.0), Vec2::new(320.0, 38.0));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(btn_rect)
                .layout(Layout::top_down(Align::Center)),
        );
        if Button::primary("Explorar catálogo")
            .icon(icons::COMPASS)
            .show(&mut child)
            .clicked()
        {
            *go_explore = true;
        }
    }
}

/// Botón circular de papelera sobre la esquina superior de la portada, visible solo cuando la
/// tarjeta está en hover o tiene el foco. `at_right` elige la esquina derecha o la izquierda.
#[allow(clippy::too_many_arguments)]
fn hover_trash_button(
    ui: &mut Ui,
    card: &egui::Response,
    poster: Rect,
    at_right: bool,
    id_salt: (&'static str, i64),
    tooltip: &str,
    reduced: bool,
) -> bool {
    if !(card.hovered() || card.has_focus()) {
        return false;
    }
    let btn_rect = Rect::from_min_size(
        egui::pos2(
            if at_right {
                poster.right() - 36.0
            } else {
                poster.left() + 8.0
            },
            poster.top() + 8.0,
        ),
        Vec2::splat(28.0),
    );
    let bid = ui.scope_id().with(id_salt);
    let bresp = ui
        .interact(btn_rect, bid, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hb = animations::hover_factor(ui, bid.with("h"), bresp.hovered(), reduced);
    ui.painter().circle_filled(
        btn_rect.center(),
        14.0,
        theme::mix(Color32::from_black_alpha(170), theme::DANGER, hb * 0.85),
    );
    icons::paint(
        ui.painter(),
        icons::TRASH,
        btn_rect.center(),
        14.0,
        theme::mix(theme::TEXT, Color32::WHITE, hb),
    );
    bresp.on_hover_text(tooltip).clicked()
}

fn grid_metrics(cw: f32) -> (usize, f32) {
    let cols = (((cw + GAP_X) / (MIN_CARD + GAP_X)).floor() as usize).clamp(2, 8);
    let card_w = ((cw - GAP_X * (cols.saturating_sub(1)) as f32) / cols as f32).floor();
    (cols, card_w)
}
