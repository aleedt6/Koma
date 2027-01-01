//! Mi lista: Guardados (favoritos), En progreso y Finalizados, todo desde SQLite.

use crate::app::{App, MyTab, ToastKind};
use crate::database::ContinueItem;
use crate::ui::animations::{self, Anim, Easing};
use crate::ui::components::{self, Button, CardEnv};
use crate::ui::{icons, theme, typography as ty};
use egui::{
    Align, Align2, Color32, CursorIcon, Id, Layout, Rect, ScrollArea, Sense, Stroke, Ui, Vec2,
};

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
                                            if hover_trash_button(
                                                ui,
                                                &resp,
                                                Rect::from_min_size(
                                                    resp.rect.min,
                                                    Vec2::new(card_w, poster_h),
                                                ),
                                                true,
                                                ("rm_fav", fav.anime_id),
                                                "Quitar de Mi lista",
                                                reduced,
                                            ) {
                                                removed = Some((fav.anime_id, fav.title.clone()));
                                            }
                                            if resp.clicked() {
                                                open_slug = Some(fav.slug.clone());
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

/// Botón circular de papelera sobre la esquina superior de la portada. `at_right` elige la
/// esquina derecha o la izquierda.
///
/// El widget se crea **siempre** (aunque solo se pinte con la tarjeta o el propio botón en
/// hover/foco): si solo existiera mientras la tarjeta está en hover, al mover el cursor sobre
/// el botón la tarjeta deja de estar «hovered» (egui solo marca como hovered el widget
/// interactivo superior), el botón desaparecía y el clic caía en la tarjeta abriendo la ficha.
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
    let active = card.hovered() || card.has_focus() || bresp.hovered() || bresp.has_focus();
    if !active {
        return false;
    }
    let hb = animations::hover_factor(ui, bid.with("h"), bresp.hovered(), reduced);
    if bresp.has_focus() {
        ui.painter()
            .circle_stroke(btn_rect.center(), 15.5, Stroke::new(1.5, theme::ACCENT));
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};
    use std::cell::Cell;

    fn press(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        }
    }

    /// La papelera que aparece al pasar el cursor por una tarjeta debe seguir existiendo cuando
    /// el cursor se mueve encima de ella: el clic sobre la papelera la activa y NO abre la ficha
    /// (clic de la tarjeta). Antes el botón solo se creaba con la tarjeta en hover; al entrar
    /// el cursor en el botón la tarjeta dejaba de estar «hovered», el botón desaparecía y el
    /// clic caía en la tarjeta.
    #[test]
    fn papelera_en_hover_no_abre_la_ficha() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let origin = Cell::new(Pos2::ZERO);
        let card_clicks = Cell::new(0);
        let trash_clicks = Cell::new(0);
        let mut t = 0.0_f64;
        let mut run = |events: Vec<Event>| {
            t += 0.05;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    time: Some(t),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(180.0, 320.0), Sense::click());
                    origin.set(rect.min);
                    let poster = Rect::from_min_size(rect.min, Vec2::new(180.0, 270.0));
                    if hover_trash_button(
                        ui,
                        &resp,
                        poster,
                        true,
                        ("test_trash", 1),
                        "Quitar",
                        false,
                    ) {
                        trash_clicks.set(trash_clicks.get() + 1);
                    }
                    if resp.clicked() {
                        card_clicks.set(card_clicks.get() + 1);
                    }
                },
            );
            out.textures_delta.clear();
        };
        for _ in 0..3 {
            run(vec![]);
        }
        let o = origin.get();
        let card_center = o + Vec2::new(90.0, 160.0);
        let trash_center = o + Vec2::new(180.0 - 36.0 + 14.0, 8.0 + 14.0);

        // Hover sobre la tarjeta (fuera de la papelera) → la papelera aparece.
        run(vec![Event::PointerMoved(card_center)]);
        run(vec![]);
        // Mover el cursor ENCIMA de la papelera y hacer clic.
        run(vec![Event::PointerMoved(trash_center)]);
        run(vec![]);
        run(vec![press(trash_center, true)]);
        run(vec![press(trash_center, false)]);
        run(vec![]);
        assert_eq!(
            trash_clicks.get(),
            1,
            "el clic en la papelera no se registró"
        );
        assert_eq!(
            card_clicks.get(),
            0,
            "el clic en la papelera abrió la ficha de la tarjeta"
        );

        // Un clic normal sobre la tarjeta (lejos de la papelera) sigue abriendo la ficha.
        run(vec![Event::PointerMoved(card_center)]);
        run(vec![press(card_center, true)]);
        run(vec![press(card_center, false)]);
        run(vec![]);
        assert_eq!(
            card_clicks.get(),
            1,
            "el clic en la tarjeta no abrió la ficha"
        );
        assert_eq!(trash_clicks.get(), 1);
    }
}
