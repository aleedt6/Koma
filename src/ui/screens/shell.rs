//! Estructura común de la interfaz: navegación superior compacta, modal de ajustes y avisos.

use crate::app::{App, Route, Tab, ToastKind, UpdateStatus, APP_VERSION};
use crate::ui::animations::{self, hover_factor, Easing};
use crate::ui::components::{icon_button, segmented, toggle, Button};
use crate::ui::{icons, theme, typography as ty};
use egui::{
    Align, Align2, Color32, CursorIcon, Layout, Margin, Order, Rect, Sense, Stroke, Ui, Vec2,
};

impl App {
    pub fn view_shell(&mut self, ui: &mut Ui) {
        egui::Panel::top("nav_bar")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(theme::SIDE_PADDING as i8, 0)),
            )
            .exact_size(theme::NAV_HEIGHT)
            .show(ui, |ui| {
                self.view_nav(ui);
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG))
            .show(ui, |ui| match self.route {
                Route::Home => self.view_home(ui),
                Route::Explore => self.view_explore(ui),
                Route::MyList => self.view_mylist(ui),
                Route::Detail => self.view_detail(ui),
            });
        self.view_toast(ui);
        if self.settings_open {
            self.view_settings_modal(ui);
        }
    }

    fn view_nav(&mut self, ui: &mut Ui) {
        let reduced = self.cfg.reduced_motion;
        let now = ui.input(|i| i.time);
        let available = ui.available_rect_before_wrap();
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            // ---- Marca: logotipo «K» + wordmark «Koma» ----
            let mark_size = 27.0;
            let mark_gap = 7.0;
            let word_font = ty::display_extrabold(20.0);
            let word = ui.painter().layout_no_wrap(
                crate::ui::brand::NAME.to_owned(),
                word_font,
                theme::TEXT,
            );
            let brand_w = mark_size + mark_gap + word.size().x;
            let (brand_rect, brand_resp) =
                ui.allocate_exact_size(Vec2::new(brand_w, 36.0), Sense::click());
            let brand_resp = brand_resp.on_hover_cursor(CursorIcon::PointingHand);
            {
                let p = ui.painter();
                let cy = brand_rect.center().y;
                crate::ui::brand::paint_mark(
                    p,
                    &self.brand_mark,
                    egui::pos2(brand_rect.left(), cy - mark_size * 0.5),
                    mark_size,
                );
                p.galley(
                    egui::pos2(
                        brand_rect.left() + mark_size + mark_gap,
                        cy - word.size().y * 0.5,
                    ),
                    word,
                    theme::TEXT,
                );
            }
            if brand_resp.clicked() {
                self.go_tab(Tab::Home);
            }
            ui.add_space(theme::SP_6 + 8.0);

            // ---- Pestañas ----
            let active_tab = self.tab;
            let mut rects = [Rect::NOTHING; 3];
            for (idx, tab) in Tab::ALL.iter().enumerate() {
                let label = tab.label();
                let galley =
                    ui.painter()
                        .layout_no_wrap(label.to_owned(), ty::medium(13.5), theme::TEXT);
                let width = 16.0 + 8.0 + galley.size().x + 28.0;
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::click());
                rects[idx] = rect;
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let active = tab == &active_tab;
                let hover = hover_factor(ui, resp.id.with("nav-h"), resp.hovered(), reduced);
                let p = ui.painter();
                if active {
                    p.rect_filled(rect, theme::rounded(theme::R_MD), theme::SURFACE_2);
                } else if hover > 0.01 {
                    p.rect_filled(
                        rect,
                        theme::rounded(theme::R_MD),
                        theme::with_alpha(theme::TEXT, 0.06 * hover),
                    );
                }
                let fg = if active {
                    theme::TEXT
                } else {
                    theme::mix(theme::TEXT_SECONDARY, theme::TEXT, hover)
                };
                let start_x = rect.center().x - (16.0 + 8.0 + galley.size().x) * 0.5;
                icons::paint(
                    p,
                    tab.icon(),
                    egui::pos2(start_x + 8.0, rect.center().y),
                    16.0,
                    fg,
                );
                p.galley(
                    egui::pos2(start_x + 24.0, rect.center().y - galley.size().y * 0.5),
                    galley,
                    fg,
                );
                if resp.clicked() && !(active && self.route == tab.route()) {
                    self.go_tab(*tab);
                }
                ui.add_space(4.0);
            }
            self.shell.nav_rects = rects;

            // Indicador animado bajo la pestaña activa.
            if let Some(idx) = Tab::ALL.iter().position(|t| t == &active_tab) {
                let r = rects[idx];
                let target_x = r.left() + 12.0;
                let target_w = r.width() - 24.0;
                if self.shell.nav_tab != Some(active_tab) {
                    if self.shell.nav_tab.is_none() {
                        self.shell.nav_x = animations::Anim::new(target_x);
                        self.shell.nav_w = animations::Anim::new(target_w);
                    }
                    self.shell.nav_tab = Some(active_tab);
                }
                self.shell.nav_x.animate_to(
                    target_x,
                    now,
                    animations::D_INDICATOR,
                    Easing::EaseOut,
                    reduced,
                );
                self.shell.nav_w.animate_to(
                    target_w,
                    now,
                    animations::D_INDICATOR,
                    Easing::EaseOut,
                    reduced,
                );
                let x = self.shell.nav_x.update(now);
                let w = self.shell.nav_w.update(now);
                if self.shell.nav_x.is_animating() || self.shell.nav_w.is_animating() {
                    ui.ctx().request_repaint();
                }
                let y = available.bottom() - 1.0;
                ui.painter().rect_filled(
                    Rect::from_min_size(egui::pos2(x, y - 1.5), Vec2::new(w.max(4.0), 2.0)),
                    theme::rounded(1),
                    theme::ACCENT,
                );
            }

            // ---- Acciones a la derecha ----
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(
                    ui,
                    icons::SETTINGS,
                    36.0,
                    18.0,
                    self.settings_open,
                    Some("Ajustes"),
                )
                .clicked()
                {
                    self.settings_open = !self.settings_open;
                    self.cache_note = None;
                }
                ui.add_space(4.0);
                if icon_button(
                    ui,
                    icons::SEARCH,
                    36.0,
                    18.0,
                    false,
                    Some("Buscar (Ctrl+F)"),
                )
                .clicked()
                {
                    self.focus_explore_search();
                }
            });
        });

        // Línea inferior muy sutil que separa la navegación del contenido.
        ui.painter().hline(
            available.x_range(),
            available.bottom() - 0.5,
            Stroke::new(1.0, theme::LINE),
        );
    }

    pub fn view_toast(&mut self, ui: &mut Ui) {
        let Some(toast) = self.toast.clone() else {
            return;
        };
        let now = ui.input(|i| i.time);
        let age = (now - toast.started) as f32;
        let alpha = if age < 0.18 {
            Easing::EaseOut.apply(age / 0.18)
        } else if age > 3.0 {
            (1.0 - (age - 3.0) / 0.8).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let color = match toast.kind {
            ToastKind::Info => theme::TEXT,
            ToastKind::Error => theme::TOAST_ERROR_TEXT,
        };
        let icon = match toast.kind {
            ToastKind::Info => icons::INFO,
            ToastKind::Error => icons::CIRCLE_ALERT,
        };
        // Los avisos van en `Order::Tooltip` (no interactivos) para que se vean también por
        // encima de modales y popovers.
        egui::Area::new(egui::Id::unique("toast_area"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_BOTTOM, [0.0, -26.0])
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(theme::with_alpha(theme::SURFACE_3, alpha))
                    .stroke(Stroke::new(
                        1.0,
                        theme::with_alpha(theme::LINE_STRONG, alpha),
                    ))
                    .corner_radius(theme::rounded(theme::R_MD))
                    .inner_margin(Margin::symmetric(14, 10))
                    .shadow(theme::shadow_soft())
                    .show(ui, |ui| {
                        ui.set_max_width(560.0);
                        ui.horizontal(|ui| {
                            icons::paint(
                                ui.painter(),
                                icon,
                                ui.cursor().min + Vec2::new(8.0, 10.0),
                                16.0,
                                theme::with_alpha(color, alpha),
                            );
                            ui.add_space(20.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&toast.text)
                                        .font(ty::medium(13.0))
                                        .color(theme::with_alpha(color, alpha)),
                                )
                                .wrap(),
                            );
                        });
                    });
            });
    }

    fn view_settings_modal(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let screen = ctx.content_rect();
        let now = ctx.input(|i| i.time);
        let before = self.cfg.clone();
        // Fondo atenuado que bloquea la interacción con el resto de la aplicación.
        // Va en `Order::Middle`: por encima de paneles y contenido, pero siempre por debajo
        // del modal (`Order::Foreground`). Si compartiera orden con el modal, al pulsar fuera
        // para cerrarlo egui lo marcaría como «capa superior» y en la siguiente apertura el
        // fondo quedaría pintado por encima del modal (oscureciéndolo y bloqueando sus clics).
        let overlay = egui::Area::new(egui::Id::unique("settings_overlay"))
            .order(Order::Middle)
            .fixed_pos(screen.min)
            .show(&ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                let a = (0.62 * (1.0 - (-(now * 12.0) as f32).exp())).clamp(0.0, 0.62);
                ui.painter()
                    .rect_filled(rect, 0, Color32::from_black_alpha((a * 255.0) as u8));
                resp
            });
        if overlay.inner.clicked() {
            self.settings_open = false;
            return;
        }

        // El modal va en `Foreground` y se crea después del fondo (`Middle`): los
        // desplegables (`ComboBox`) abren sus popups también en `Foreground` y, al
        // abrirse, pasan por encima del modal. Con `Order::Tooltip` los popups quedaban
        // ocultos detrás del modal y no se podía seleccionar ninguna opción.
        egui::Area::new(egui::Id::unique("settings_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            // Permite que el primer pase de medida use toda la altura disponible (el contenido
            // se desplaza dentro si no cabe, p. ej. en ventanas de 720 px).
            .default_size([628.0, (screen.height() - 24.0).max(300.0)])
            .show(&ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::SURFACE_1)
                    .stroke(Stroke::new(1.0, theme::LINE_STRONG))
                    .corner_radius(theme::rounded(theme::R_XL))
                    .inner_margin(Margin::same(24))
                    .shadow(theme::shadow_popup())
                    .show(ui, |ui| {
                        // La barra de scroll flota en una franja propia a la derecha del
                        // contenido (16 px) para no superponerse a controles ni textos.
                        const CONTENT_W: f32 = 564.0;
                        const SCROLLBAR_GUTTER: f32 = 16.0;
                        ui.set_width(CONTENT_W + SCROLLBAR_GUTTER);

                        // Cabecera fija (siempre visible aunque el cuerpo se desplace).
                        ui.scope(|ui| {
                            ui.set_width(CONTENT_W);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Ajustes")
                                        .font(ty::display_bold(22.0))
                                        .color(theme::TEXT),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if icon_button(
                                        ui,
                                        icons::X,
                                        32.0,
                                        17.0,
                                        false,
                                        Some("Cerrar (Esc)"),
                                    )
                                    .clicked()
                                    {
                                        self.settings_open = false;
                                    }
                                });
                            });
                        });
                        ui.add_space(8.0);

                        // Cuerpo desplazable: solo esta zona muestra la barra de scroll.
                        let scroll_max_h = (screen.height() - 190.0).max(160.0);
                        egui::ScrollArea::vertical()
                            .id_salt("settings_scroll")
                            .max_height(scroll_max_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.set_width(CONTENT_W);

                        // ---- Reproducción ----
                        section_title(ui, "Reproducción");
                        setting_row(ui, "Movimiento reducido", None, |ui| {
                            toggle(ui, "Movimiento reducido", &mut self.cfg.reduced_motion);
                        });
                        setting_row(ui, "Reproducción automática", None, |ui| {
                            toggle(ui, "Reproducción automática", &mut self.cfg.autoplay_next);
                        });
                        setting_row(ui, "Idioma preferido", None, |ui| {
                            let options = [
                                ("auto", "Automático"),
                                ("sub", "Subtitulado"),
                                ("latino", "Español latino"),
                                ("castellano", "Español castellano"),
                                ("original", "Idioma original"),
                            ];
                            let current = self.cfg.audio_language.clone();
                            let label = options
                                .iter()
                                .find(|(k, _)| *k == current)
                                .map(|(_, l)| *l)
                                .unwrap_or("Automático");
                            egui::ComboBox::from_id_salt("cfg_lang")
                                .selected_text(label)
                                .width(180.0)
                                .show_ui(ui, |ui| {
                                    for (key, text) in options {
                                        ui.selectable_value(
                                            &mut self.cfg.audio_language,
                                            key.to_string(),
                                            text,
                                        );
                                    }
                                });
                        });
                        setting_row(ui, "Calidad preferida", None, |ui| {
                            let options = [
                                ("auto", "Automática"),
                                ("480p", "480p"),
                                ("720p", "720p"),
                                ("1080p", "1080p"),
                                ("1440p", "1440p"),
                                ("2160p", "2160p"),
                            ];
                            let current = self.cfg.preferred_quality.clone();
                            let label = options
                                .iter()
                                .find(|(k, _)| *k == current)
                                .map(|(_, l)| *l)
                                .unwrap_or("Automática");
                            egui::ComboBox::from_id_salt("cfg_quality")
                                .selected_text(label)
                                .width(168.0)
                                .show_ui(ui, |ui| {
                                    for (key, text) in options {
                                        ui.selectable_value(
                                            &mut self.cfg.preferred_quality,
                                            key.to_string(),
                                            text,
                                        );
                                    }
                                });
                        });
                        setting_row(ui, "Usar otro idioma si falta", None, |ui| {
                            toggle(ui, "Usar otro idioma si falta", &mut self.cfg.accept_other_audio);
                        });
                        setting_row(ui, "Servidor preferido", None, |ui| {
                            let options = [
                                ("auto", "Automático — Mejor disponible"),
                                ("HLS", "HLS"),
                                ("MP4Upload", "MP4Upload"),
                                ("YourUpload", "YourUpload"),
                            ];
                            let current = self.cfg.preferred_server.clone();
                            let label = options
                                .iter()
                                .find(|(k, _)| *k == current)
                                .map(|(_, l)| *l)
                                .unwrap_or("Automático — Mejor disponible");
                            egui::ComboBox::from_id_salt("cfg_server")
                                .selected_text(label)
                                .width(220.0)
                                .show_ui(ui, |ui| {
                                    for (key, text) in options {
                                        ui.selectable_value(
                                            &mut self.cfg.preferred_server,
                                            key.to_string(),
                                            text,
                                        );
                                    }
                                });
                        });

                        ui.add_space(4.0);
                        section_title(ui, "Saltar contenido");
                        setting_skip_mode(ui, "Openings", &mut self.cfg.skip_openings);
                        setting_skip_mode(ui, "Endings", &mut self.cfg.skip_endings);
                        setting_skip_mode(ui, "Recapitulaciones", &mut self.cfg.skip_recaps);

                        ui.add_space(4.0);
                        section_title(ui, "Rendimiento");
                        setting_row(
                            ui,
                            "Decodificación por hardware",
                            Some("Se aplica al reiniciar."),
                            |ui| {
                                toggle(ui, "Decodificación por hardware", &mut self.cfg.hwdec);
                            },
                        );
                        setting_row(ui, "Caché de imágenes en memoria", None, |ui| {
                            egui::ComboBox::from_id_salt("cfg_mem")
                                .selected_text(format!("{} MB", self.cfg.image_cache_mb))
                                .width(168.0)
                                .show_ui(ui, |ui| {
                                    for mb in [64usize, 128, 256, 512] {
                                        ui.selectable_value(
                                            &mut self.cfg.image_cache_mb,
                                            mb,
                                            format!("{mb} MB"),
                                        );
                                    }
                                });
                        });
                        setting_row(ui, "Descargas simultáneas", None, |ui| {
                            egui::ComboBox::from_id_salt("cfg_dl")
                                .selected_text(self.cfg.max_downloads.to_string())
                                .width(168.0)
                                .show_ui(ui, |ui| {
                                    for n in [4usize, 6, 8, 10] {
                                        ui.selectable_value(
                                            &mut self.cfg.max_downloads,
                                            n,
                                            n.to_string(),
                                        );
                                    }
                                });
                        });

                        ui.add_space(4.0);
                        section_title_with_action(ui, "Datos", |ui| {
                            if Button::secondary("Limpiar caché").height(32.0).show(ui).clicked()
                            {
                                let images = self.paths.clear_image_cache();
                                let responses = self.db.clear_response_cache().unwrap_or(0);
                                tracing::debug!(
                                    "caché local eliminada: {images} imágenes, {responses} respuestas"
                                );
                                self.cache_note = Some("Caché eliminada.".into());
                            }
                        });
                        if let Some(note) = &self.cache_note {
                            ui.label(
                                egui::RichText::new(note)
                                    .font(ty::regular(12.0))
                                    .color(theme::SUCCESS),
                            );
                        }

                        // ---- Actualizaciones (GitHub Releases) ----
                        ui.add_space(4.0);
                        let (status_text, status_color, can_check, can_install) =
                            match &self.update.status {
                                UpdateStatus::Idle => (
                                    String::new(),
                                    theme::TEXT_MUTED,
                                    true,
                                    false,
                                ),
                                UpdateStatus::Checking => (
                                    "Buscando actualizaciones…".to_string(),
                                    theme::TEXT_SECONDARY,
                                    false,
                                    false,
                                ),
                                UpdateStatus::UpToDate => (
                                    "Al día.".to_string(),
                                    theme::TEXT_MUTED,
                                    true,
                                    false,
                                ),
                                UpdateStatus::Available(info) => (
                                    format!("Nueva versión {} disponible.", info.version),
                                    theme::ACCENT_HOVER,
                                    true,
                                    true,
                                ),
                                UpdateStatus::Downloading { done, total } => (
                                    if *total > 0 {
                                        format!(
                                            "Descargando actualización… {} %",
                                            (done.saturating_mul(100) / total).min(100)
                                        )
                                    } else {
                                        "Descargando actualización…".to_string()
                                    },
                                    theme::TEXT_SECONDARY,
                                    false,
                                    false,
                                ),
                                UpdateStatus::Installing => (
                                    "Instalando actualización y reiniciando Koma…".to_string(),
                                    theme::TEXT_SECONDARY,
                                    false,
                                    false,
                                ),
                                UpdateStatus::Error(e) => {
                                    (e.clone(), theme::DANGER, true, false)
                                }
                            };
                        let btn_check = Button::secondary("Buscar actualizaciones").height(32.0);
                        let btn_install = Button::primary("Instalar actualización").height(32.0);
                        let mut do_check = false;
                        let mut do_install = false;
                        section_title_with_action(ui, "Actualizaciones", |ui| {
                            if can_install {
                                if btn_install.show(ui).clicked() {
                                    do_install = true;
                                }
                            } else if btn_check.enabled(can_check).show(ui).clicked() {
                                do_check = true;
                            }
                        });
                        if !status_text.is_empty() {
                            ui.label(
                                egui::RichText::new(&status_text)
                                    .font(ty::regular(12.0))
                                    .color(status_color),
                            );
                        }
                        if do_install {
                            self.install_update();
                        } else if do_check {
                            self.check_updates(true);
                        }
                            });
                        // Pie fijo: versión, información de libmpv y botón «Listo».
                        ui.add_space(8.0);
                        ui.scope(|ui| {
                            ui.set_width(CONTENT_W);
                            ui.painter().hline(
                                ui.available_rect_before_wrap().x_range(),
                                ui.cursor().top(),
                                Stroke::new(1.0, theme::LINE),
                            );
                            ui.add_space(10.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(CONTENT_W, 38.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} {APP_VERSION}",
                                            crate::ui::brand::NAME
                                        ))
                                        .font(ty::medium(12.5))
                                        .color(theme::TEXT_SECONDARY),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if Button::primary("Listo")
                                            .min_width(96.0)
                                            .show(ui)
                                            .clicked()
                                        {
                                            self.settings_open = false;
                                        }
                                    });
                                },
                            );
                        });
                    });
            });

        // Guardar preferencias si cambiaron en este frame.
        if self.cfg != before {
            self.cfg.clamp();
            self.images.set_budget_mb(self.cfg.image_cache_mb);
            self.images.set_concurrency(self.cfg.max_downloads);
            crate::ui::set_reduced_motion(&ctx, self.cfg.reduced_motion);
            let _ = self.db.save_config(&self.cfg);
            ctx.request_repaint();
        }
    }
}

fn section_title(ui: &mut Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .font(ty::semibold(12.5))
            .color(theme::TEXT_MUTED),
    );
    ui.add_space(2.0);
}

fn section_title_with_action(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
    ui.painter().text(
        egui::pos2(rect.left(), rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        ty::semibold(12.5),
        theme::TEXT_MUTED,
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    add(&mut child);
    ui.add_space(2.0);
}

fn setting_row(ui: &mut Ui, title: &str, desc: Option<&str>, control: impl FnOnce(&mut Ui)) {
    let row_h = if desc.is_some() { 40.0 } else { 32.0 };
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), row_h),
        Layout::left_to_right(Align::Center),
        |ui| {
            if let Some(desc) = desc {
                ui.allocate_ui_with_layout(
                    Vec2::new(380.0, row_h),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new(title)
                                .font(ty::medium(13.5))
                                .color(theme::TEXT),
                        );
                        ui.label(
                            egui::RichText::new(desc)
                                .font(ty::regular(12.0))
                                .color(theme::TEXT_MUTED),
                        );
                    },
                );
            } else {
                ui.label(
                    egui::RichText::new(title)
                        .font(ty::medium(13.5))
                        .color(theme::TEXT),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                control(ui);
            });
        },
    );
}

fn setting_skip_mode(ui: &mut Ui, title: &str, mode: &mut crate::core::config::SkipMode) {
    setting_row(ui, title, None, |ui| {
        let mut sel = mode.index();
        if segmented(
            ui,
            title,
            &["Manual", "Automático", "Desactivado"],
            &mut sel,
        ) {
            *mode = crate::core::config::SkipMode::from_index(sel);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Id, Modifiers, PointerButton, Pos2, RawInput};
    use std::cell::{Cell, RefCell};

    fn raw_frame(time: f64, events: Vec<Event>) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
            time: Some(time),
            events,
            ..Default::default()
        }
    }

    fn press_release(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        }
    }

    /// El modal de ajustes debe ser totalmente interactivo: los interruptores responden y los
    /// desplegables (`ComboBox`) abren su popup por encima del modal y permiten elegir una
    /// opción (antes el modal estaba en `Order::Tooltip` y los popups, en `Order::Foreground`,
    /// quedaban ocultos detrás y no se podía seleccionar nada).
    #[test]
    fn modal_de_ajustes_permite_toggles_y_desplegables() {
        let ctx = egui::Context::default();
        crate::ui::typography::install(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0));

        let reduced = Cell::new(false);
        let overlay_clicks = Cell::new(0);
        let toggle_rect = Cell::new(Rect::NOTHING);
        let combo_rect = Cell::new(Rect::NOTHING);
        let combo_id = Cell::new(Id::NULL);
        let server = RefCell::new("auto".to_string());

        let run_frame = |time: f64, events: Vec<Event>| {
            let mut output = ctx.run_pass(raw_frame(time, events), |ctx| {
                // Fondo atenuado (bloquea el resto de la app): `Middle`, siempre bajo el modal.
                let overlay = egui::Area::new(Id::unique("t_settings_overlay"))
                    .order(Order::Middle)
                    .fixed_pos(screen.min)
                    .show(ctx, |ui| {
                        let (_rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                        resp
                    });
                if overlay.inner.clicked() {
                    overlay_clicks.set(overlay_clicks.get() + 1);
                }
                // Modal: mismo orden que el overlay y creado después.
                egui::Area::new(Id::unique("t_settings_modal"))
                    .order(Order::Foreground)
                    .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                    .default_size([628.0, (screen.height() - 24.0).max(300.0)])
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(theme::SURFACE_1)
                            .inner_margin(Margin::same(24))
                            .show(ui, |ui| {
                                ui.set_width(580.0);
                                egui::ScrollArea::vertical()
                                    .id_salt("t_settings_scroll")
                                    .max_height((screen.height() - 76.0).max(240.0))
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        ui.set_width(580.0);
                                        // Fila con interruptor.
                                        let row = ui.allocate_ui_with_layout(
                                            Vec2::new(ui.available_width(), 48.0),
                                            Layout::left_to_right(Align::Center),
                                            |ui| {
                                                ui.allocate_ui_with_layout(
                                                    Vec2::new(380.0, 46.0),
                                                    Layout::top_down(Align::LEFT),
                                                    |ui| {
                                                        ui.add_space(4.0);
                                                        ui.label("Movimiento reducido");
                                                        ui.label("Desactiva las animaciones.");
                                                    },
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        let mut v = reduced.get();
                                                        let resp = toggle(ui, "t_reduced", &mut v);
                                                        reduced.set(v);
                                                        resp.rect
                                                    },
                                                )
                                                .inner
                                            },
                                        );
                                        toggle_rect.set(row.inner);
                                        ui.add_space(6.0);
                                        // Fila con desplegable.
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(ui.available_width(), 48.0),
                                            Layout::left_to_right(Align::Center),
                                            |ui| {
                                                ui.allocate_ui_with_layout(
                                                    Vec2::new(380.0, 46.0),
                                                    Layout::top_down(Align::LEFT),
                                                    |ui| {
                                                        ui.add_space(4.0);
                                                        ui.label("Servidor preferido");
                                                    },
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        let mut sel = server.borrow().clone();
                                                        let options = [
                                                            ("auto", "Automático"),
                                                            ("HLS", "HLS"),
                                                            ("MP4Upload", "MP4Upload"),
                                                        ];
                                                        let label = options
                                                            .iter()
                                                            .find(|(k, _)| *k == sel)
                                                            .map(|(_, l)| *l)
                                                            .unwrap_or("Automático");
                                                        let resp = egui::ComboBox::from_id_salt(
                                                            "t_server",
                                                        )
                                                        .selected_text(label)
                                                        .width(168.0)
                                                        .show_ui(ui, |ui| {
                                                            for (key, text) in options {
                                                                ui.selectable_value(
                                                                    &mut sel,
                                                                    key.to_string(),
                                                                    text,
                                                                );
                                                            }
                                                        });
                                                        *server.borrow_mut() = sel;
                                                        combo_rect.set(resp.response.rect);
                                                        combo_id.set(resp.response.id);
                                                        resp.response.rect
                                                    },
                                                )
                                                .inner
                                            },
                                        );
                                        // Relleno para forzar el desplazamiento interno del modal.
                                        for k in 0..14 {
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(ui.available_width(), 54.0),
                                                Layout::left_to_right(Align::Center),
                                                |ui| {
                                                    ui.label(format!("Fila de relleno {k}"));
                                                },
                                            );
                                        }
                                    });
                            });
                    });
            });
            output.textures_delta.clear();
        };

        let mut t = 0.0_f64;
        for _ in 0..6 {
            t += 0.05;
            run_frame(t, vec![]);
        }
        let tr = toggle_rect.get();
        let cr = combo_rect.get();
        assert!(tr.is_positive(), "no se obtuvo el rect del interruptor");
        assert!(cr.is_positive(), "no se obtuvo el rect del desplegable");

        // 1) Clic en el interruptor.
        let tp = tr.center();
        t += 0.05;
        run_frame(t, vec![Event::PointerMoved(tp)]);
        t += 0.05;
        run_frame(t, vec![press_release(tp, true)]);
        t += 0.05;
        run_frame(t, vec![press_release(tp, false)]);
        t += 0.05;
        run_frame(t, vec![]);
        assert!(reduced.get(), "el interruptor no recibió el clic");
        assert_eq!(
            overlay_clicks.get(),
            0,
            "el overlay robó el clic del interruptor"
        );

        // 2) Clic en el desplegable: el popup debe abrirse por encima del modal.
        let cp = cr.center();
        t += 0.05;
        run_frame(t, vec![Event::PointerMoved(cp)]);
        t += 0.05;
        run_frame(t, vec![press_release(cp, true)]);
        t += 0.05;
        run_frame(t, vec![press_release(cp, false)]);
        t += 0.05;
        run_frame(t, vec![]);
        assert!(
            egui::ComboBox::is_open(&ctx, combo_id.get()),
            "el desplegable no se abrió"
        );

        // 3) Localizar las opciones del popup (rects nuevos bajo el desplegable) y elegir «HLS».
        t += 0.05;
        run_frame(t, vec![]);
        let mut options: Vec<Rect> = ctx
            .interactive_rects_last_pass()
            .into_iter()
            .filter(|r| {
                r.top() >= cr.bottom() - 2.0
                    && r.bottom() <= cr.bottom() + 260.0
                    && r.left() >= cr.left() - 80.0
                    && r.right() <= cr.right() + 80.0
                    && r.height() >= 14.0
                    && r.height() <= 40.0
                    && r.width() >= 40.0
            })
            .collect();
        options.sort_by(|a, b| a.top().partial_cmp(&b.top()).unwrap());
        assert_eq!(
            options.len(),
            3,
            "se esperaban 3 opciones del desplegable, encontradas: {options:?}"
        );
        let target = options[1].center();
        let layer = ctx.layer_id_at(target).expect("capa bajo la opción");
        assert_ne!(
            layer,
            egui::LayerId::new(Order::Tooltip, Id::unique("t_settings_modal")),
            "el popup no puede estar por debajo del modal"
        );
        t += 0.05;
        run_frame(t, vec![Event::PointerMoved(target)]);
        t += 0.05;
        run_frame(t, vec![press_release(target, true)]);
        t += 0.05;
        run_frame(t, vec![press_release(target, false)]);
        t += 0.05;
        run_frame(t, vec![]);
        assert_eq!(
            server.borrow().as_str(),
            "HLS",
            "la opción del desplegable no se pudo seleccionar"
        );
        assert_eq!(
            overlay_clicks.get(),
            0,
            "el overlay robó algún clic del modal"
        );

        // 4) Clic fuera del modal (sobre el fondo): lo cierra; después, el modal debe seguir
        //    recibiendo clics (el overlay no puede quedar marcado por encima del modal).
        let outside = egui::pos2(40.0, 40.0);
        t += 0.05;
        run_frame(t, vec![Event::PointerMoved(outside)]);
        t += 0.05;
        run_frame(t, vec![press_release(outside, true)]);
        t += 0.05;
        run_frame(t, vec![press_release(outside, false)]);
        t += 0.05;
        run_frame(t, vec![]);
        assert_eq!(
            overlay_clicks.get(),
            1,
            "el clic fuera del modal no llegó al fondo"
        );
        for _ in 0..3 {
            t += 0.05;
            run_frame(t, vec![]);
        }
        // Segundo clic en el interruptor: debe alternar de nuevo y no tocar el fondo.
        t += 0.05;
        run_frame(t, vec![Event::PointerMoved(tp)]);
        t += 0.05;
        run_frame(t, vec![press_release(tp, true)]);
        t += 0.05;
        run_frame(t, vec![press_release(tp, false)]);
        t += 0.05;
        run_frame(t, vec![]);
        assert!(
            !reduced.get(),
            "tras cerrar con un clic fuera, el interruptor del modal dejó de recibir clics"
        );
        assert_eq!(
            overlay_clicks.get(),
            1,
            "tras un clic fuera, el overlay quedó por encima del modal y robó el siguiente clic"
        );
    }
}
