//! Pantalla Explorar: búsqueda instantánea con debounce, filtros compactos (género, año,
//! estado, tipo, orden), cuadrícula adaptable virtualizada y carga progresiva.

use crate::app::{App, FilterKind};
use crate::providers::animeav1::{CATEGORIES, GENRES, MAX_YEAR, MIN_YEAR, ORDERS, STATUSES};
use crate::ui::components::{self, menu_item, Button, CardEnv};
use crate::ui::{animations, icons, paint, theme, typography as ty};
use egui::{Align, Layout, Rect, ScrollArea, Sense, Ui, Vec2};

const GRID_MIN_CARD: f32 = 164.0;
const GRID_GAP_X: f32 = 20.0;
const GRID_GAP_Y: f32 = 24.0;

fn label_for(options: &[(&'static str, &'static str)], slug: &str) -> Option<&'static str> {
    options.iter().find(|(k, _)| *k == slug).map(|(_, l)| *l)
}

/// Opciones de filtro de texto («Todos» + catálogo real). Devuelve si cambió la selección.
fn string_filter_options(
    ui: &mut Ui,
    options: &[(&'static str, &'static str)],
    current: &mut String,
) -> bool {
    let mut chosen = false;
    if menu_item(ui, "Todos", current.is_empty(), None) {
        current.clear();
        chosen = true;
    }
    for (slug, label) in options {
        if menu_item(ui, label, current == *slug, None) {
            *current = (*slug).to_string();
            chosen = true;
        }
    }
    chosen
}

impl App {
    pub fn view_explore(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        let reduced = self.cfg.reduced_motion;
        let appear =
            animations::screen_appear(ui, egui::Id::unique(("screen_anim", "explore")), reduced);
        ui.set_opacity(appear);

        // Si nunca se inicializó (p. ej. acceso directo), lanza la primera carga.
        if !self.explore.initialized {
            self.explore.initialized = true;
            self.spawn_explore(true);
        }

        let width = ui.available_width();
        let (side, cw) = theme::content_metrics(width);

        // ---------------------------------------------------------- cabecera
        let mut open_anchor: Option<(FilterKind, Rect)> = None;
        let mut clear_filters_clicked = false;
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
                        // Título + contador real de resultados.
                        let (title_rect, _) =
                            ui.allocate_exact_size(Vec2::new(cw, 36.0), Sense::hover());
                        ui.painter().text(
                            egui::pos2(title_rect.left(), title_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            "Explorar",
                            ty::display_bold(26.0),
                            theme::TEXT,
                        );
                        if !self.explore.loading && self.explore.error.is_none() {
                            let count_text = if !self.explore.query.trim().is_empty() {
                                let n = self.explore.items.len();
                                if self.explore.total_results > n as u32
                                    && self.explore.total_results > 0
                                {
                                    format!("{} resultados", self.explore.total_results)
                                } else if n == 1 {
                                    "1 resultado".to_string()
                                } else {
                                    format!("{n} resultados")
                                }
                            } else if self.explore.total_results > 0 {
                                format!("{} títulos", self.explore.total_results)
                            } else {
                                String::new()
                            };
                            if !count_text.is_empty() {
                                ui.painter().text(
                                    egui::pos2(title_rect.right(), title_rect.center().y + 2.0),
                                    egui::Align2::RIGHT_CENTER,
                                    count_text,
                                    ty::regular(12.5),
                                    theme::TEXT_MUTED,
                                );
                            }
                        }
                        ui.add_space(12.0);

                        // Campo de búsqueda.
                        let search_w = cw.clamp(240.0, 560.0);
                        let req_focus = self.explore.focus_search;
                        let sresp = components::search_field(
                            ui,
                            "explore_search",
                            &mut self.explore.query,
                            "Buscar anime…",
                            search_w,
                            44.0,
                            req_focus,
                        );
                        if sresp.response.has_focus() {
                            self.explore.focus_search = false;
                        }
                        if sresp.changed {
                            if self.explore.query.trim().is_empty() {
                                self.explore.pending = true;
                                self.explore.pending_since = now - 1.0;
                            } else {
                                self.explore.schedule(now);
                            }
                        }
                        ui.add_space(12.0);

                        // Filtros compactos (se envuelven en ventanas estrechas o con zoom alto).
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                            let filters = self.explore.filters.clone();
                            let order_slug = if filters.order.is_empty() {
                                "default"
                            } else {
                                filters.order.as_str()
                            };
                            let entries: [(FilterKind, &str, Option<String>); 5] = [
                                (
                                    FilterKind::Genre,
                                    "Género",
                                    label_for(GENRES, &filters.genre).map(str::to_owned),
                                ),
                                (FilterKind::Year, "Año", filters.year.map(|y| y.to_string())),
                                (
                                    FilterKind::Status,
                                    "Estado",
                                    label_for(STATUSES, &filters.status).map(str::to_owned),
                                ),
                                (
                                    FilterKind::Category,
                                    "Tipo",
                                    label_for(CATEGORIES, &filters.category).map(str::to_owned),
                                ),
                                (
                                    FilterKind::Order,
                                    "Orden",
                                    label_for(ORDERS, order_slug)
                                        .filter(|l| *l != "Relevancia")
                                        .map(str::to_owned),
                                ),
                            ];
                            for (kind, label, value) in entries {
                                let text = match &value {
                                    Some(v) => format!("{label}: {v}"),
                                    None => label.to_string(),
                                };
                                let open = self.explore.open_filter == Some(kind);
                                let r = components::select_field(
                                    ui,
                                    &text,
                                    value.is_some(),
                                    open,
                                    92.0,
                                    34.0,
                                );
                                if r.clicked() {
                                    self.explore.open_filter = if open { None } else { Some(kind) };
                                }
                                if self.explore.open_filter == Some(kind) {
                                    open_anchor = Some((kind, r.rect));
                                }
                            }
                            if self.explore.filters.active_count() > 0 {
                                ui.add_space(4.0);
                                if Button::ghost("Limpiar filtros")
                                    .icon(icons::X)
                                    .height(34.0)
                                    .show(ui)
                                    .clicked()
                                {
                                    clear_filters_clicked = true;
                                }
                            }
                        });
                        ui.add_space(6.0);
                    },
                );
            },
        );

        if clear_filters_clicked {
            self.explore.filters.clear();
            self.explore.open_filter = None;
            self.explore.pending = true;
            self.explore.pending_since = now - 1.0;
        }

        // ------------------------------------------------------ popup de filtro
        if let (Some(kind), Some((_, anchor))) = (self.explore.open_filter, open_anchor) {
            let popup_id = egui::Id::unique(("explore_filter_popup", kind));
            let pop = components::popover(ui, popup_id, anchor, 250.0, false, |ui| {
                let mut chosen = false;
                ScrollArea::vertical()
                    .id_salt(("filter_opts", kind))
                    .max_height(330.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| match kind {
                        FilterKind::Genre => {
                            chosen =
                                string_filter_options(ui, GENRES, &mut self.explore.filters.genre);
                        }
                        FilterKind::Year => {
                            if menu_item(
                                ui,
                                "Cualquier año",
                                self.explore.filters.year.is_none(),
                                None,
                            ) {
                                self.explore.filters.year = None;
                                chosen = true;
                            }
                            for y in (MIN_YEAR..=MAX_YEAR).rev() {
                                let sel = self.explore.filters.year == Some(y);
                                if menu_item(ui, &y.to_string(), sel, None) {
                                    self.explore.filters.year = Some(y);
                                    chosen = true;
                                }
                            }
                        }
                        FilterKind::Status => {
                            chosen = string_filter_options(
                                ui,
                                STATUSES,
                                &mut self.explore.filters.status,
                            );
                        }
                        FilterKind::Category => {
                            chosen = string_filter_options(
                                ui,
                                CATEGORIES,
                                &mut self.explore.filters.category,
                            );
                        }
                        FilterKind::Order => {
                            let current = if self.explore.filters.order.is_empty() {
                                "default".to_string()
                            } else {
                                self.explore.filters.order.clone()
                            };
                            for (slug, label) in ORDERS {
                                let sel = current == *slug;
                                if menu_item(ui, label, sel, None) {
                                    self.explore.filters.order = if *slug == "default" {
                                        String::new()
                                    } else {
                                        (*slug).to_string()
                                    };
                                    chosen = true;
                                }
                            }
                        }
                    });
                chosen
            });
            let clicked_inside = pop.response.contains_pointer();
            if pop.inner {
                self.explore.open_filter = None;
                self.explore.pending = true;
                self.explore.pending_since = now - 1.0;
            } else if ui.input(|i| i.pointer.any_click())
                && !clicked_inside
                && !anchor.contains(
                    ui.input(|i| i.pointer.interact_pos())
                        .unwrap_or(egui::Pos2::ZERO),
                )
            {
                self.explore.open_filter = None;
            }
        }

        // -------------------------------------------------------------- estados
        let grid_area = ui.available_rect_before_wrap();
        if self.explore.loading && self.explore.items.is_empty() {
            let p = ui.painter_at(grid_area);
            let c = egui::pos2(grid_area.center().x, grid_area.center().y - 12.0);
            paint::spinner(&p, c, 15.0, now, theme::ACCENT, 2.4);
            p.text(
                c + Vec2::new(0.0, 30.0),
                egui::Align2::CENTER_CENTER,
                if self.explore.query.trim().is_empty() {
                    "Cargando catálogo…"
                } else {
                    "Buscando…"
                },
                ty::medium(14.0),
                theme::TEXT_SECONDARY,
            );
            ui.ctx().request_repaint();
            return;
        }
        if let Some(err) = self.explore.error.clone() {
            if self.explore.items.is_empty() {
                let p = ui.painter_at(grid_area);
                let c = grid_area.center();
                let cx = c.x;
                icons::paint(
                    &p,
                    icons::WIFI_OFF,
                    egui::pos2(cx, c.y - 64.0),
                    30.0,
                    theme::TEXT_MUTED,
                );
                p.text(
                    egui::pos2(cx, c.y - 24.0),
                    egui::Align2::CENTER_CENTER,
                    "No se pudo cargar el catálogo",
                    ty::display_bold(20.0),
                    theme::TEXT,
                );
                components::wrapped_text_centered(
                    &p,
                    &err,
                    cx,
                    c.y - 6.0,
                    ty::regular(13.5),
                    theme::TEXT_SECONDARY,
                    480.0,
                    3,
                );
                if Button::primary("Reintentar")
                    .icon(icons::REFRESH_CW)
                    .show_centered(ui, egui::pos2(cx, c.y + 60.0), 200.0)
                {
                    self.spawn_explore(true);
                }
                return;
            }
        }
        if self.explore.items.is_empty() && !self.explore.loading {
            let p = ui.painter_at(grid_area);
            let c = grid_area.center();
            let cx = c.x;
            icons::paint(
                &p,
                icons::SEARCH,
                egui::pos2(cx, c.y - 46.0),
                30.0,
                theme::TEXT_MUTED,
            );
            let heading = if self.explore.query.trim().is_empty() {
                "No hay títulos con estos filtros"
            } else {
                "Sin resultados"
            };
            p.text(
                egui::pos2(cx, c.y - 8.0),
                egui::Align2::CENTER_CENTER,
                heading,
                ty::display_bold(20.0),
                theme::TEXT,
            );
            // Anchos medidos reales (no estimados) para que la fila de botones quede
            // centrada exactamente en `cx`.
            let btn_clear = Button::secondary("Limpiar filtros").height(38.0);
            let btn_query = Button::secondary("Limpiar búsqueda").height(38.0);
            let show_clear = self.explore.filters.active_count() > 0;
            let show_query = !self.explore.query.trim().is_empty();
            let gap = 10.0;
            let buttons_w = (if show_clear {
                btn_clear.measure(ui)
            } else {
                0.0
            }) + (if show_query {
                btn_query.measure(ui)
            } else {
                0.0
            }) + if show_clear && show_query { gap } else { 0.0 };
            if buttons_w > 0.0 {
                let btn_row =
                    Rect::from_center_size(egui::pos2(cx, c.y + 40.0), Vec2::new(buttons_w, 38.0));
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(btn_row)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                child.spacing_mut().item_spacing.x = gap;
                let mut clear_all = false;
                if show_clear && btn_clear.show(&mut child).clicked() {
                    self.explore.filters.clear();
                    clear_all = true;
                }
                if show_query && btn_query.show(&mut child).clicked() {
                    self.explore.query.clear();
                    clear_all = true;
                }
                if clear_all {
                    self.explore.pending = true;
                    self.explore.pending_since = now - 1.0;
                }
            }
            return;
        }

        // ---------------------------------------------------- cuadrícula virtualizada
        let items = self.explore.items.clone();
        let cols =
            (((cw + GRID_GAP_X) / (GRID_MIN_CARD + GRID_GAP_X)).floor() as usize).clamp(2, 8);
        let card_w = ((cw - GRID_GAP_X * (cols.saturating_sub(1)) as f32) / cols as f32).floor();
        let poster_h = (card_w * 1.5).round();
        let card_h = poster_h + 10.0 + 40.0 + 18.0;
        let row_h = card_h + GRID_GAP_Y;
        let rows = items.len().div_ceil(cols);
        let reduced = self.cfg.reduced_motion;
        let reset = self.explore.scroll_reset;
        self.explore.scroll_reset = false;

        let mut clicked_slug: Option<String> = None;
        let mut scroll = ScrollArea::vertical()
            .id_salt("explore_grid")
            .auto_shrink([false, false]);
        if reset {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        let out = scroll.show_rows(ui, row_h, rows, |ui, row_range| {
            let mut env = CardEnv {
                images: &mut self.images,
                providers: &self.providers,
                bus: &self.bus,
                reduced_motion: reduced,
                now,
            };
            for row in row_range {
                ui.allocate_ui_with_layout(
                    Vec2::new(width, row_h),
                    Layout::left_to_right(Align::Min),
                    |ui| {
                        ui.add_space(side);
                        ui.spacing_mut().item_spacing.x = GRID_GAP_X;
                        for col in 0..cols {
                            let idx = row * cols + col;
                            let Some(item) = items.get(idx) else {
                                break;
                            };
                            let resp = components::poster_card(
                                ui,
                                &mut env,
                                &item.title,
                                &item.cover,
                                &item.kind,
                                card_w,
                            );
                            if resp.clicked() {
                                clicked_slug = Some(item.slug.clone());
                            }
                        }
                    },
                );
            }
        });

        // --------------------------------------------------- carga progresiva
        let near_bottom =
            out.state.clamped_offset().y + out.inner_rect.height() >= out.content_size.y - 360.0;
        let mut trigger_more = false;
        if near_bottom
            && self.explore.has_next
            && !self.explore.loading
            && !self.explore.loading_more
            && self.explore.load_more_error.is_none()
        {
            trigger_more = true;
        }

        // Pie de carga (fuera del scroll): estado de "cargar más" o reintento.
        let footer_h = 34.0;
        let footer_rect = Rect::from_min_size(
            egui::pos2(
                grid_area.left(),
                ui.available_rect_before_wrap().bottom() - footer_h,
            ),
            Vec2::new(width, footer_h),
        );
        if self.explore.loading_more {
            let p = ui.painter_at(footer_rect);
            let c = footer_rect.center();
            paint::spinner(
                &p,
                c - Vec2::new(52.0, 0.0),
                8.0,
                now,
                theme::TEXT_SECONDARY,
                2.0,
            );
            p.text(
                c + Vec2::new(6.0, 0.0),
                egui::Align2::CENTER_CENTER,
                "Cargando más títulos…",
                ty::regular(12.5),
                theme::TEXT_SECONDARY,
            );
            ui.ctx().request_repaint();
        } else if self.explore.load_more_error.is_some() {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(footer_rect)
                    .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
            );
            if Button::ghost("No se pudo cargar más · Reintentar")
                .icon(icons::REFRESH_CW)
                .height(30.0)
                .show(&mut child)
                .clicked()
            {
                self.explore.load_more_error = None;
                trigger_more = true;
            }
        } else if !self.explore.has_next && !self.explore.loading && items.len() > cols {
            // Fin de resultados: línea discreta, sin contadores decorativos.
            let p = ui.painter_at(footer_rect);
            p.text(
                footer_rect.center(),
                egui::Align2::CENTER_CENTER,
                "Fin de los resultados",
                ty::regular(12.0),
                theme::TEXT_MUTED,
            );
        }

        if trigger_more {
            self.spawn_explore(false);
        }
        if let Some(slug) = clicked_slug {
            self.open_detail(&slug);
        }
    }
}
