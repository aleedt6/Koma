//! Piloto automático de desarrollo: recorre la aplicación real (red, SQLite, libmpv y UI)
//! y guarda capturas internas de egui para la auditoría visual, sin inyectar entrada.
//!
//! Uso: cargo run --example autopilot
//! Variables: `KOMA_DATA_DIR` (perfil aislado), `KOMA_AUTO_OUT` (carpeta de salida),
//! `KOMA_AUTO_SCRIPT` (main | features | resume | layout | marks | multi), `KOMA_AUTO_SIZE`, `KOMA_AUTO_ZOOM`,
//! `KOMA_AUTO_POS` y `KOMA_LOG`. Se aceptan los alias históricos `ANIMEPLAYER_*`.

use koma::app::{App, ExploreFilters, FilterKind, MyTab, PlayerMenu, Route, Tab, ToastKind};
use koma::core::config::SkipMode;
use koma::database::ProgressUpdate;
use koma::ui::icons;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

type StepFn = Box<dyn FnMut(&mut App, &egui::Context)>;
type WaitFn = Box<dyn Fn(&App) -> bool>;

struct Step {
    delay_ms: u64,
    label: &'static str,
    run: StepFn,
    /// Condición opcional que debe cumplirse antes de ejecutar el paso (con tiempo máximo).
    wait: Option<WaitFn>,
    max_wait_ms: u64,
}

struct Auto {
    app: App,
    steps: Vec<Step>,
    idx: usize,
    next_due: f64,
    finish_at: Option<f64>,
    wait_started: Option<f64>,
}

fn save_shot(ctx: &egui::Context, out_dir: &Path, name: &'static str) {
    let path = out_dir.join(format!("{name}.png"));
    let path_log = path.clone();
    ctx.request_screenshot(move |img| {
        let [w, h] = img.resolution();
        let mut buf: Vec<u8> = Vec::with_capacity(w * h * 4);
        for p in img.pixels() {
            let [r, g, b, a] = p.to_srgba_unmultiplied();
            buf.extend_from_slice(&[r, g, b, a]);
        }
        match image::save_buffer(&path, &buf, w as u32, h as u32, image::ColorType::Rgba8) {
            Ok(()) => println!("AUTO_SHOT {} ({w}x{h})", path_log.display()),
            Err(e) => println!("AUTO_SHOT_ERR {}: {e}", path_log.display()),
        }
    });
}

/// Variable de entorno del autopilot: `KOMA_AUTO_<NAME>` o, como alias histórico,
/// `ANIMEPLAYER_AUTO_<NAME>`.
fn auto_env(name: &str) -> Option<String> {
    [
        format!("KOMA_AUTO_{name}"),
        format!("ANIMEPLAYER_AUTO_{name}"),
    ]
    .iter()
    .find_map(|key| std::env::var(key).ok().filter(|v| !v.is_empty()))
}

fn main() -> eframe::Result<()> {
    let out_dir = auto_env("OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("koma-auto"));
    let _ = std::fs::create_dir_all(&out_dir);
    if let Ok(f) = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(out_dir.join("autopilot.log"))
    {
        let writer = Mutex::new(f);
        let filter = ["KOMA_LOG", "ANIMEPLAYER_LOG"]
            .iter()
            .find_map(|key| {
                std::env::var(key)
                    .ok()
                    .and_then(|v| tracing_subscriber::EnvFilter::try_new(v).ok())
            })
            .unwrap_or_else(|| tracing_subscriber::EnvFilter::new("info"));
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_ansi(false)
            .with_writer(writer)
            .try_init();
    }

    let script = auto_env("SCRIPT").unwrap_or_else(|| "main".into());
    let (win_w, win_h) = auto_env("SIZE")
        .and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))
        })
        .unwrap_or((1440.0, 1000.0));
    let zoom: f32 = auto_env("ZOOM").and_then(|s| s.parse().ok()).unwrap_or(1.0);

    // Posición opcional de la ventana (p. ej. `-1800,40` para usar el monitor secundario).
    let pos: Option<[f32; 2]> = auto_env("POS").and_then(|s| {
        let (x, y) = s.split_once(',')?;
        Some([x.trim().parse().ok()?, y.trim().parse().ok()?])
    });

    let rt = koma::app::init_runtime();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Koma Autopilot")
        .with_inner_size([win_w, win_h])
        .with_min_inner_size([960.0, 600.0]);
    if let Some(p) = pos {
        viewport = viewport.with_position(egui::pos2(p[0], p[1]));
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let out_clone = out_dir.clone();
    let result = eframe::run_native(
        "Koma Autopilot",
        options,
        Box::new(move |cc| {
            if (zoom - 1.0).abs() > 0.001 {
                cc.egui_ctx.set_zoom_factor(zoom);
            }
            let mut app = App::new(cc);
            // Perfil de prueba: sin sonido audible y con animaciones normales.
            app.cfg.volume = 0.0;
            app.cfg.muted = true;
            let mut steps: Vec<Step> = Vec::new();
            match script.as_str() {
                "features" => build_features(&mut steps, out_clone.clone()),
                "resume" => build_resume(&mut steps, out_clone.clone()),
                "layout" => build_layout(&mut steps, out_clone.clone()),
                "marks" => build_marks(&mut steps, out_clone.clone()),
                "multi" => build_multi(&mut steps, out_clone.clone()),
                _ => build_script(&mut steps, out_clone.clone()),
            }
            let now = cc.egui_ctx.input(|i| i.time);
            Ok(Box::new(Auto {
                app,
                steps,
                idx: 0,
                next_due: now + 8.5,
                finish_at: None,
                wait_started: None,
            }))
        }),
    );
    rt.shutdown_timeout(Duration::from_millis(800));
    result
}

fn push(
    steps: &mut Vec<Step>,
    delay_ms: u64,
    label: &'static str,
    run: impl FnMut(&mut App, &egui::Context) + 'static,
) {
    steps.push(Step {
        delay_ms,
        label,
        run: Box::new(run),
        wait: None,
        max_wait_ms: 0,
    });
}

/// Paso que espera (sondeando) a que se cumpla `wait`, con un máximo de `max_wait_ms`.
fn push_wait(
    steps: &mut Vec<Step>,
    delay_ms: u64,
    max_wait_ms: u64,
    label: &'static str,
    wait: impl Fn(&App) -> bool + 'static,
    run: impl FnMut(&mut App, &egui::Context) + 'static,
) {
    steps.push(Step {
        delay_ms,
        label,
        run: Box::new(run),
        wait: Some(Box::new(wait)),
        max_wait_ms,
    });
}

fn push_shot(
    steps: &mut Vec<Step>,
    delay_ms: u64,
    label: &'static str,
    out_dir: &Path,
    name: &'static str,
) {
    let dir = out_dir.to_path_buf();
    push(steps, delay_ms, label, move |_app, ctx| {
        save_shot(ctx, &dir, name)
    });
}

fn build_script(steps: &mut Vec<Step>, out_dir: PathBuf) {
    // 1) Inicio
    push_shot(steps, 0, "inicio", &out_dir, "01_home");

    // 2) Explorar (catálogo real)
    push(steps, 400, "ir a explorar", |app, _ctx| {
        app.go_tab(Tab::Explore)
    });
    push_shot(steps, 4500, "explorar", &out_dir, "02_explore");

    // 3) Búsqueda instantánea
    push(steps, 200, "buscar naruto", |app, ctx| {
        app.explore.query = "naruto".into();
        let now = ctx.input(|i| i.time);
        app.explore.schedule(now - 1.0);
    });
    push_shot(
        steps,
        3500,
        "resultados naruto",
        &out_dir,
        "03_search_naruto",
    );

    // 4) Búsqueda por título alternativo en inglés (AniList → AnimeAV1)
    push(steps, 200, "buscar attack on titan", |app, ctx| {
        app.explore.query = "attack on titan".into();
        let now = ctx.input(|i| i.time);
        app.explore.schedule(now - 1.0);
    });
    push_shot(
        steps,
        9000,
        "resultados título alternativo",
        &out_dir,
        "04_search_alt",
    );

    // 5) Filtros compactos + popup abierto
    push(steps, 200, "filtros de catálogo", |app, ctx| {
        app.explore.query.clear();
        app.explore.filters = ExploreFilters {
            genre: "accion".into(),
            year: None,
            status: "emision".into(),
            category: "tv-anime".into(),
            order: "score".into(),
        };
        let now = ctx.input(|i| i.time);
        app.explore.schedule(now - 1.0);
    });
    push_shot(
        steps,
        4000,
        "catálogo filtrado",
        &out_dir,
        "05_explore_filters",
    );
    push(steps, 200, "abrir filtro género", |app, _ctx| {
        app.explore.open_filter = Some(FilterKind::Genre);
    });
    push_shot(steps, 500, "popup de filtro", &out_dir, "06_filter_popup");
    push(steps, 200, "cerrar popup", |app, _ctx| {
        app.explore.open_filter = None
    });

    // 6) Año + estado vacío
    push(steps, 200, "filtro de año sin resultados", |app, ctx| {
        app.explore.filters = ExploreFilters {
            year: Some(1991),
            status: "proximamente".into(),
            category: "ova".into(),
            ..Default::default()
        };
        let now = ctx.input(|i| i.time);
        app.explore.schedule(now - 1.0);
    });
    push_shot(steps, 3500, "estado vacío", &out_dir, "07_explore_empty");

    // 7) Mi lista vacía
    push(steps, 200, "limpiar y abrir mi lista", |app, _ctx| {
        app.explore.filters.clear();
        app.explore.query.clear();
        app.mylist.tab = Some(MyTab::Saved);
        app.go_tab(Tab::MyList);
    });
    push_shot(steps, 1200, "mi lista vacía", &out_dir, "08_mylist_empty");

    // 8) Ficha (Frieren) + favorito
    push(steps, 200, "abrir ficha", |app, _ctx| {
        app.open_detail("sousou-no-frieren")
    });
    push_shot(steps, 5000, "ficha", &out_dir, "09_detail");
    push(steps, 300, "guardar en mi lista", |app, _ctx| {
        app.toggle_favorite()
    });
    push_shot(steps, 900, "ficha guardada", &out_dir, "10_detail_saved");

    // 9) Reproducción real
    push(steps, 300, "reproducir episodio 1", |app, _ctx| {
        app.play_from_detail(1)
    });
    push_shot(
        steps,
        700,
        "reproductor cargando",
        &out_dir,
        "11_player_loading",
    );
    push_shot(
        steps,
        6500,
        "reproductor reproduciendo",
        &out_dir,
        "12_player_playing",
    );
    push(steps, 300, "pausar", |app, _ctx| {
        if let Some(p) = app.player.as_mut() {
            let _ = p.session.toggle_pause();
        }
    });
    push_shot(
        steps,
        600,
        "reproductor en pausa",
        &out_dir,
        "13_player_paused",
    );
    push(steps, 200, "abrir menú de configuración", |app, ctx| {
        if let Some(p) = app.player.as_mut() {
            p.last_activity = ctx.input(|i| i.time);
            p.menu = Some(PlayerMenu::Settings);
            p.menu_anchor = Some(egui::Rect::from_min_size(
                egui::pos2(1440.0 - 132.0, 872.0),
                egui::vec2(38.0, 38.0),
            ));
            let _ = p.session.toggle_pause();
        }
    });
    push_shot(
        steps,
        700,
        "menú del reproductor",
        &out_dir,
        "14_player_menu",
    );
    push(
        steps,
        200,
        "cerrar menú y siguiente episodio",
        |app, _ctx| {
            if let Some(p) = app.player.as_mut() {
                p.menu = None;
            }
            app.play_relative_episode(1);
        },
    );
    push_shot(
        steps,
        6500,
        "episodio siguiente",
        &out_dir,
        "15_player_next",
    );
    push(steps, 300, "volver a la ficha", |app, _ctx| {
        app.exit_player()
    });
    push_shot(
        steps,
        1500,
        "ficha con progreso",
        &out_dir,
        "16_detail_progress",
    );

    // 10) Mi lista: en progreso y guardados
    push(steps, 200, "mi lista en progreso", |app, _ctx| {
        app.mylist.tab = Some(MyTab::InProgress);
        app.go_tab(Tab::MyList);
    });
    push_shot(
        steps,
        1500,
        "mi lista en progreso",
        &out_dir,
        "17_mylist_progress",
    );
    push(steps, 200, "mi lista guardados", |app, _ctx| {
        app.mylist.tab = Some(MyTab::Saved);
    });
    push_shot(
        steps,
        700,
        "mi lista guardados",
        &out_dir,
        "18_mylist_saved",
    );

    // 11) Finalizados (se marca un anime de 1 episodio como visto en la base local)
    push(steps, 200, "marcar anime corto como visto", |app, _ctx| {
        let _ = app.db.save_progress(&ProgressUpdate {
            anime_id: 4507,
            slug: "sudachi-no-maoujou".into(),
            title: "Sudachi no Maoujou".into(),
            cover: "https://cdn.animeav1.com/covers/4507.jpg".into(),
            kind: "TV Anime".into(),
            year: Some(2026),
            episode: 1,
            episode_title: None,
            thumbnail: "https://cdn.animeav1.com/thumbnails/4507.jpg".into(),
            position: 1420.0,
            duration: 1420.0,
            watched: Some(true),
            episode_count: 1,
        });
        app.mylist.tab = Some(MyTab::Finished);
        app.mylist.dirty = true;
    });
    push_shot(
        steps,
        1600,
        "mi lista finalizados",
        &out_dir,
        "19_mylist_finished",
    );

    // 12) Modal de ajustes
    push(steps, 200, "abrir ajustes", |app, _ctx| {
        app.settings_open = true
    });
    push_shot(steps, 700, "ajustes", &out_dir, "20_settings");
    push(steps, 200, "cerrar ajustes", |app, _ctx| {
        app.settings_open = false
    });

    // 13) Inicio tras la actividad (Continuar viendo, última reproducción…)
    push(steps, 200, "volver a inicio", |app, _ctx| {
        app.go_tab(Tab::Home)
    });
    push_shot(
        steps,
        1800,
        "inicio con actividad",
        &out_dir,
        "21_home_activity",
    );

    // 14) Pantalla completa real
    push(
        steps,
        200,
        "reproducir para pantalla completa",
        |app, _ctx| {
            app.open_detail("sousou-no-frieren");
        },
    );
    push(steps, 3000, "reanudar y pantalla completa", |app, _ctx| {
        // continúa desde el episodio/episodio guardado
        if let Some(d) = &app.detail {
            if let Some(target) = d.continue_target() {
                app.play_from_detail(target);
            }
        }
    });
    push(steps, 6500, "activar pantalla completa", |app, _ctx| {
        app.toggle_fullscreen()
    });
    push_shot(steps, 2500, "pantalla completa", &out_dir, "22_fullscreen");
    push(
        steps,
        600,
        "salir de pantalla completa y del reproductor",
        |app, _ctx| {
            app.toggle_fullscreen();
            app.exit_player();
        },
    );
    push_shot(steps, 1200, "ficha final", &out_dir, "23_detail_final");
    let _ = ToastKind::Info;
    let _ = Route::Detail;
    let _ = &out_dir;
}

/// Funcionalidades nuevas: AniSkip (manual, automático, supresión tras retroceso), tarjeta de
/// siguiente episodio con cuenta atrás, cancelación, autoplay real, OSD de volumen y ajustes.
fn playing_at_least(secs: f64) -> impl Fn(&App) -> bool {
    move |app| {
        app.player
            .as_ref()
            .map(|p| {
                matches!(
                    p.session.state,
                    koma::player::playback::PlaybackState::Playing
                ) && p.session.position >= secs
            })
            .unwrap_or(false)
    }
}

fn build_features(steps: &mut Vec<Step>, out_dir: PathBuf) {
    // ---------- Episodio 1: AniSkip en modo Manual ----------
    push(steps, 0, "abrir ficha Frieren", |app, _ctx| {
        app.cfg.skip_openings = SkipMode::Manual;
        app.cfg.skip_endings = SkipMode::Manual;
        app.cfg.skip_recaps = SkipMode::Manual;
        app.open_detail("sousou-no-frieren");
    });
    push(steps, 4200, "reproducir episodio 1", |app, _ctx| {
        app.play_from_detail(1)
    });
    push_wait(
        steps,
        200,
        40000,
        "esperar reproducción dentro del opening",
        playing_at_least(5.5),
        |_, _| {},
    );
    push_shot(
        steps,
        0,
        "botón AniSkip manual (controles ocultos)",
        &out_dir,
        "30_skip_button_manual",
    );
    push(steps, 150, "pulsar Saltar opening (S)", |app, ctx| {
        if let Some(p) = app.player.as_mut() {
            if let Some(kind) = p.session.skip_active() {
                let now = ctx.input(|i| i.time);
                app.osd_hint(
                    Some(icons::SKIP_FORWARD),
                    kind.skipped_label().to_string(),
                    now,
                );
            }
        }
    });
    push_wait(
        steps,
        100,
        3000,
        "esperar salto manual",
        playing_at_least(92.5),
        |_, _| {},
    );
    push_shot(
        steps,
        200,
        "tras saltar opening",
        &out_dir,
        "31_after_manual_skip_opening",
    );
    push(
        steps,
        200,
        "ir al tramo final (ending + cuenta atrás)",
        |app, ctx| {
            app.cfg.skip_openings = SkipMode::Manual;
            app.cfg.skip_endings = SkipMode::Manual;
            let now = ctx.input(|i| i.time);
            if let Some(p) = app.player.as_mut() {
                let target = (p.session.duration - 12.0).max(0.0);
                p.last_activity = now - 10.0;
                p.osd = None;
                p.session.seek_absolute(target);
            }
        },
    );
    push_wait(
        steps,
        60,
        9000,
        "esperar tramo final",
        |app| {
            app.player
                .as_ref()
                .map(|p| {
                    p.session.duration > 0.0
                        && (p.session.position >= p.session.duration - 11.4
                            || matches!(
                                p.session.state,
                                koma::player::playback::PlaybackState::Ended
                            ))
                })
                .unwrap_or(false)
        },
        |_, _| {},
    );
    push_shot(
        steps,
        350,
        "botón ending y tarjeta siguiente episodio",
        &out_dir,
        "34_ending_and_next_card",
    );
    push(
        steps,
        150,
        "cancelar reproducción automática",
        |app, _ctx| {
            if let Some(p) = app.player.as_mut() {
                p.session.cancel_autoplay();
            }
        },
    );
    push_shot(
        steps,
        500,
        "tarjeta cancelada",
        &out_dir,
        "35_next_cancelled",
    );
    push(steps, 150, "saltar ending manualmente", |app, ctx| {
        if let Some(p) = app.player.as_mut() {
            if let Some(kind) = p.session.skip_active() {
                let now = ctx.input(|i| i.time);
                app.osd_hint(
                    Some(icons::SKIP_FORWARD),
                    kind.skipped_label().to_string(),
                    now,
                );
            }
        }
    });
    push_wait(
        steps,
        80,
        9000,
        "esperar fin de episodio",
        |app| {
            app.player
                .as_ref()
                .map(|p| {
                    matches!(
                        p.session.state,
                        koma::player::playback::PlaybackState::Ended
                    )
                })
                .unwrap_or(false)
        },
        |_, _| {},
    );
    push_shot(
        steps,
        350,
        "fin de episodio con autoplay cancelado",
        &out_dir,
        "36_ended_cancelled",
    );

    // ---------- Episodio 2: opening automático + supresión tras retroceso ----------
    push(
        steps,
        200,
        "episodio 2 con opening automático",
        |app, _ctx| {
            app.cfg.skip_openings = SkipMode::Auto;
            app.cfg.skip_endings = SkipMode::Off;
            app.switch_episode_in_player(2);
        },
    );
    // El opening del episodio 2 empieza en 6.576 s y termina en 96.576 s (AniSkip real).
    push_wait(
        steps,
        200,
        45000,
        "esperar salto automático del opening (ep2)",
        playing_at_least(97.0),
        |_, _| {},
    );
    push_shot(
        steps,
        60,
        "salto automático de opening",
        &out_dir,
        "32_auto_skip_opening",
    );
    push(steps, 200, "retroceder manualmente a 25 s", |app, ctx| {
        let now = ctx.input(|i| i.time);
        if let Some(p) = app.player.as_mut() {
            p.last_activity = now - 10.0;
            p.osd = None;
            p.session.seek_absolute(25.0);
        }
    });
    push_wait(
        steps,
        60,
        5000,
        "esperar retroceso sin volver a saltar",
        playing_at_least(27.0),
        |_, _| {},
    );
    push_shot(
        steps,
        100,
        "retroceso sin volver a saltar",
        &out_dir,
        "33_rewind_no_auto_skip",
    );

    // ---------- Cuenta atrás de los últimos 6 s y autoplay real al episodio 3 ----------
    push(
        steps,
        150,
        "ir a los últimos 6 s del episodio 2",
        |app, ctx| {
            let now = ctx.input(|i| i.time);
            if let Some(p) = app.player.as_mut() {
                let target = (p.session.duration - 6.0).max(0.0);
                p.last_activity = now - 10.0;
                p.osd = None;
                p.session.seek_absolute(target);
            }
        },
    );
    push_wait(
        steps,
        60,
        9000,
        "esperar cuenta atrás",
        |app| {
            app.player
                .as_ref()
                .map(|p| {
                    p.session.duration > 0.0
                        && (p.session.position >= p.session.duration - 5.6
                            || matches!(
                                p.session.state,
                                koma::player::playback::PlaybackState::Ended
                            ))
                })
                .unwrap_or(false)
        },
        |_, _| {},
    );
    push_shot(
        steps,
        250,
        "cuenta atrás siguiente episodio",
        &out_dir,
        "37_next_card_countdown",
    );
    push_wait(
        steps,
        200,
        30000,
        "esperar autoplay al episodio 3",
        |app| {
            app.player
                .as_ref()
                .map(|p| {
                    p.session.ctx.episode == 3
                        && p.session.position >= 1.5
                        && matches!(
                            p.session.state,
                            koma::player::playback::PlaybackState::Playing
                        )
                })
                .unwrap_or(false)
        },
        |_, _| {},
    );
    push_shot(
        steps,
        0,
        "autoplay al episodio 3",
        &out_dir,
        "38_autoplay_ep3",
    );

    // ---------- OSD de volumen (sin mostrar los controles) y menú ----------
    push(steps, 250, "OSD volumen 70 %", |app, ctx| {
        let now = ctx.input(|i| i.time);
        if let Some(p) = app.player.as_mut() {
            p.last_activity = now - 10.0;
            p.osd = None;
        }
        app.osd_volume(70.0, false, now);
    });
    push_shot(steps, 240, "OSD volumen", &out_dir, "39_volume_osd");
    push(steps, 200, "OSD volumen silenciado 35 %", |app, ctx| {
        let now = ctx.input(|i| i.time);
        app.osd_volume(35.0, true, now);
    });
    push_shot(
        steps,
        240,
        "OSD volumen silenciado",
        &out_dir,
        "40_volume_osd_muted",
    );
    push(
        steps,
        300,
        "guardar posición y abrir menú del reproductor",
        |app, ctx| {
            let now = ctx.input(|i| i.time);
            if let Some(p) = app.player.as_mut() {
                p.osd = None;
                p.session.seek_absolute(130.0);
                p.last_activity = now;
                p.menu = Some(PlayerMenu::Settings);
                let w = ctx.content_rect().width();
                let h = ctx.content_rect().height();
                p.menu_anchor = Some(egui::Rect::from_min_size(
                    egui::pos2(w - 108.0, h - 70.0),
                    egui::vec2(38.0, 38.0),
                ));
            }
        },
    );
    push_shot(
        steps,
        600,
        "menú del reproductor sobre el botón",
        &out_dir,
        "41_player_menu_above",
    );
    push(steps, 300, "salir y abrir ajustes", |app, _ctx| {
        if let Some(p) = app.player.as_mut() {
            p.menu = None;
        }
        app.exit_player();
        app.settings_open = true;
    });
    push_shot(
        steps,
        900,
        "ajustes con AniSkip",
        &out_dir,
        "42_settings_aniskip",
    );
    push(steps, 200, "cerrar ajustes", |app, _ctx| {
        app.settings_open = false
    });
}

/// Recorrido corto por todas las pantallas (para comprobar tamaños de ventana y escalado DPI).
fn build_layout(steps: &mut Vec<Step>, out_dir: PathBuf) {
    // La app recuerda la última sección; el recorrido siempre empieza en Inicio.
    push(steps, 0, "ir a inicio", |app, _ctx| app.go_tab(Tab::Home));
    push_wait(
        steps,
        0,
        30000,
        "esperar catálogo de Inicio",
        |app| app.home.data.is_some() && !app.home.loading,
        |_, _| {},
    );
    push_shot(steps, 2200, "inicio", &out_dir, "L1_home");
    push(steps, 200, "ir a explorar", |app, _ctx| {
        app.go_tab(Tab::Explore)
    });
    push_wait(
        steps,
        0,
        25000,
        "esperar catálogo de Explorar",
        |app| !app.explore.loading && !app.explore.items.is_empty(),
        |_, _| {},
    );
    push_shot(steps, 1600, "explorar", &out_dir, "L2_explore");
    push(steps, 200, "abrir ficha Frieren", |app, _ctx| {
        app.open_detail("sousou-no-frieren")
    });
    push_wait(
        steps,
        0,
        25000,
        "esperar ficha",
        |app| {
            app.detail
                .as_ref()
                .map(|d| d.bundle.is_some() && !d.loading)
                .unwrap_or(false)
        },
        |_, _| {},
    );
    push_shot(steps, 1600, "ficha", &out_dir, "L3_detail");
    push(steps, 200, "abrir ajustes", |app, _ctx| {
        app.settings_open = true
    });
    push_shot(steps, 600, "ajustes", &out_dir, "L4_settings");
    push(steps, 200, "cerrar ajustes y reproducir", |app, _ctx| {
        app.settings_open = false;
        app.play_from_detail(1);
    });
    push_wait(
        steps,
        0,
        40000,
        "esperar reproducción",
        |app| {
            app.player
                .as_ref()
                .map(|p| {
                    matches!(
                        p.session.state,
                        koma::player::playback::PlaybackState::Playing
                    ) && p.session.position >= 1.0
                })
                .unwrap_or(false)
        },
        |_, _| {},
    );
    push(steps, 100, "pausar para mostrar controles", |app, ctx| {
        let now = ctx.input(|i| i.time);
        if let Some(p) = app.player.as_mut() {
            let _ = p.session.toggle_pause();
            p.last_activity = now;
        }
    });
    push_shot(steps, 500, "reproductor", &out_dir, "L5_player");
    push(steps, 200, "volver y abrir mi lista", |app, _ctx| {
        app.exit_player();
        app.mylist.tab = Some(MyTab::Saved);
        app.go_tab(Tab::MyList);
    });
    push_shot(steps, 1200, "mi lista", &out_dir, "L6_mylist");
    // Estado vacío de Explorar (sin resultados): texto y botón centrados.
    push(steps, 200, "buscar sin resultados", |app, ctx| {
        app.go_tab(Tab::Explore);
        app.explore.query = "zzzzqqq".into();
        app.explore.pending = true;
        app.explore.pending_since = ctx.input(|i| i.time) - 1.0;
    });
    push_wait(
        steps,
        0,
        15000,
        "esperar estado vacío de Explorar",
        |app| {
            !app.explore.loading
                && app.explore.items.is_empty()
                && app.explore.query == "zzzzqqq"
                && app.explore.error.is_none()
        },
        |_, _| {},
    );
    push_shot(
        steps,
        600,
        "explorar sin resultados",
        &out_dir,
        "L7_explore_empty",
    );
}

/// Progreso manual: marcar/desmarcar un episodio, marcar la temporada completa, ver el anime
/// en «Finalizados», desmarcar un episodio (vuelve a «En progreso») y quitarlo de ahí.
/// Usa los mismos métodos que invocan los botones de la interfaz.
/// Flujo multiproveedor: ficha de un anime exclusivo de un proveedor externo, reproducción
/// con stream directo del addon y búsqueda unificada.
fn build_multi(steps: &mut Vec<Step>, out_dir: PathBuf) {
    push(steps, 0, "ir a inicio", |app, _ctx| app.go_tab(Tab::Home));
    push_wait(
        steps,
        0,
        30000,
        "esperar catálogo de Inicio",
        |app| app.home.data.is_some() && !app.home.loading,
        |_, _| {},
    );
    push_shot(steps, 1200, "inicio", &out_dir, "U1_home");
    push(steps, 300, "abrir ficha externa", |app, _ctx| {
        app.open_detail("latanime:frieren-mas-alla-del-final-del-viaje-latino")
    });
    push_wait(
        steps,
        0,
        30000,
        "esperar ficha externa",
        |app| {
            app.detail
                .as_ref()
                .map(|d| d.bundle.is_some() && !d.loading)
                .unwrap_or(false)
        },
        |_, _| {},
    );
    push_shot(steps, 1500, "ficha externa", &out_dir, "U2_detail_external");
    push(steps, 200, "reproducir episodio externo", |app, _ctx| {
        app.play_from_detail(1)
    });
    push_wait(
        steps,
        0,
        45000,
        "esperar reproducción externa",
        |app| {
            app.player
                .as_ref()
                .map(|p| {
                    matches!(
                        p.session.state,
                        koma::player::playback::PlaybackState::Playing
                    ) && p.session.position >= 1.0
                })
                .unwrap_or(false)
        },
        |_, _| {},
    );
    push(steps, 100, "pausar para mostrar controles", |app, ctx| {
        let now = ctx.input(|i| i.time);
        if let Some(p) = app.player.as_mut() {
            let _ = p.session.toggle_pause();
            p.last_activity = now;
        }
    });
    push_shot(
        steps,
        500,
        "reproductor externo",
        &out_dir,
        "U3_player_external",
    );
    push(steps, 200, "salir y abrir explorar", |app, _ctx| {
        app.exit_player();
        app.go_tab(Tab::Explore);
    });
    push(steps, 300, "buscar título externo", |app, ctx| {
        app.explore.query = "Frieren: Más allá del final del viaje".into();
        app.explore.pending = true;
        app.explore.pending_since = ctx.input(|i| i.time) - 1.0;
    });
    push_wait(
        steps,
        0,
        25000,
        "esperar búsqueda unificada",
        |app| !app.explore.loading && !app.explore.items.is_empty(),
        |_, _| {},
    );
    push_shot(steps, 1500, "búsqueda unificada", &out_dir, "U4_search");
}

fn build_marks(steps: &mut Vec<Step>, out_dir: PathBuf) {
    push_wait(
        steps,
        0,
        30000,
        "esperar catálogo de Inicio",
        |app| app.home.data.is_some() && !app.home.loading,
        |_, _| {},
    );
    push(steps, 300, "abrir ficha Frieren", |app, _ctx| {
        app.open_detail("sousou-no-frieren")
    });
    push_wait(
        steps,
        0,
        25000,
        "esperar ficha",
        |app| {
            app.detail
                .as_ref()
                .map(|d| d.bundle.is_some() && !d.loading)
                .unwrap_or(false)
        },
        |_, _| {},
    );
    push_shot(steps, 1800, "ficha antes", &out_dir, "M1_detail_before");
    push(steps, 300, "marcar episodio 1 como visto", |app, _ctx| {
        app.toggle_detail_episode_watched(1)
    });
    push_shot(
        steps,
        800,
        "episodio 1 visto",
        &out_dir,
        "M2_detail_ep1_watched",
    );
    push(steps, 200, "abrir Mi lista En progreso", |app, _ctx| {
        app.mylist.tab = Some(MyTab::InProgress);
        app.go_tab(Tab::MyList);
    });
    push_shot(
        steps,
        1000,
        "Mi lista En progreso",
        &out_dir,
        "M3_mylist_in_progress",
    );
    push(steps, 200, "volver a la ficha", |app, _ctx| {
        app.open_detail("sousou-no-frieren")
    });
    push_wait(
        steps,
        0,
        15000,
        "esperar ficha 2",
        |app| {
            app.detail
                .as_ref()
                .map(|d| d.bundle.is_some() && !d.loading)
                .unwrap_or(false)
        },
        |_, _| {},
    );
    push(steps, 300, "marcar temporada como vista", |app, _ctx| {
        app.set_detail_season_watched(true)
    });
    push_shot(
        steps,
        1000,
        "temporada marcada como vista",
        &out_dir,
        "M4_detail_season_watched",
    );
    push(steps, 200, "abrir Mi lista Finalizados", |app, _ctx| {
        app.mylist.tab = Some(MyTab::Finished);
        app.go_tab(Tab::MyList);
    });
    push_shot(
        steps,
        1000,
        "Mi lista Finalizados",
        &out_dir,
        "M5_mylist_finished",
    );
    push(steps, 200, "abrir ficha de nuevo", |app, _ctx| {
        app.open_detail("sousou-no-frieren")
    });
    push_wait(
        steps,
        0,
        15000,
        "esperar ficha 3",
        |app| {
            app.detail
                .as_ref()
                .map(|d| d.bundle.is_some() && !d.loading)
                .unwrap_or(false)
        },
        |_, _| {},
    );
    push(steps, 400, "desmarcar episodio 28", |app, _ctx| {
        app.toggle_detail_episode_watched(28)
    });
    push(
        steps,
        200,
        "abrir Mi lista En progreso (de nuevo)",
        |app, _ctx| {
            app.mylist.tab = Some(MyTab::InProgress);
            app.go_tab(Tab::MyList);
        },
    );
    push_shot(
        steps,
        1000,
        "Mi lista En progreso tras desmarcar",
        &out_dir,
        "M6_mylist_in_progress_again",
    );
    push(steps, 200, "desmarcar temporada completa", |app, _ctx| {
        app.open_detail("sousou-no-frieren")
    });
    push_wait(
        steps,
        0,
        15000,
        "esperar ficha 4",
        |app| {
            app.detail
                .as_ref()
                .map(|d| d.bundle.is_some() && !d.loading)
                .unwrap_or(false)
        },
        |_, _| {},
    );
    push(steps, 300, "desmarcar temporada", |app, _ctx| {
        app.set_detail_season_watched(false)
    });
    push_shot(
        steps,
        1000,
        "temporada desmarcada",
        &out_dir,
        "M7_detail_season_unmarked",
    );
    push(
        steps,
        200,
        "marcar temporada otra vez para probar quitar",
        |app, _ctx| app.set_detail_season_watched(true),
    );
    push(
        steps,
        300,
        "quitar de En progreso (flujo del botón)",
        |app, _ctx| {
            // Deja el anime en progreso (desmarca el último episodio) y lo quita como hace la
            // papelera de «En progreso».
            app.toggle_detail_episode_watched(28);
            if let Some(id) = app
                .mylist
                .in_progress
                .first()
                .map(|s| s.anime_id)
                .or_else(|| {
                    app.detail
                        .as_ref()
                        .and_then(|d| d.bundle.as_ref().map(|b| b.detail.id))
                })
            {
                let _ = app.db.remove_anime_progress(id);
            }
            app.mylist.dirty = true;
            app.mylist.tab = Some(MyTab::InProgress);
            app.go_tab(Tab::MyList);
        },
    );
    push_shot(
        steps,
        1100,
        "Mi lista En progreso vacía tras quitar",
        &out_dir,
        "M8_mylist_in_progress_removed",
    );
}

/// Persistencia entre reinicios: Inicio con "Continuar viendo", ficha con progreso y
/// reanudación real en la posición guardada (mismo perfil que `features`).
fn build_resume(steps: &mut Vec<Step>, out_dir: PathBuf) {
    push_shot(steps, 0, "inicio tras reinicio", &out_dir, "50_resume_home");
    push(steps, 300, "abrir ficha Frieren", |app, _ctx| {
        app.open_detail("sousou-no-frieren")
    });
    push_shot(
        steps,
        2800,
        "ficha con progreso persistido",
        &out_dir,
        "51_resume_detail",
    );
    push(steps, 300, "continuar episodio", |app, _ctx| {
        if let Some(d) = &app.detail {
            if let Some(target) = d.continue_target() {
                app.play_from_detail(target);
            }
        }
    });
    push_wait(
        steps,
        200,
        60000,
        "esperar reanudación",
        |app| {
            app.player
                .as_ref()
                .map(|p| {
                    // `has_video` garantiza que el primer fotograma ya está decodificado: evita
                    // capturar el reproductor en negro mientras mpv aún busca la posición.
                    p.session.has_video
                        && matches!(
                            p.session.state,
                            koma::player::playback::PlaybackState::Playing
                        )
                        && p.session.position > 1.0
                })
                .unwrap_or(false)
        },
        |_, _| {},
    );
    push(
        steps,
        150,
        "pausar para ver el tiempo reanudado",
        |app, ctx| {
            let now = ctx.input(|i| i.time);
            if let Some(p) = app.player.as_mut() {
                let _ = p.session.toggle_pause();
                p.last_activity = now;
            }
        },
    );
    push_shot(
        steps,
        500,
        "reproducción reanudada",
        &out_dir,
        "52_resumed_paused",
    );
    push(steps, 300, "volver", |app, _ctx| app.exit_player());
    push(steps, 500, "fin", |_, _| {});
}

impl Auto {
    fn tick(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if let Some(finish) = self.finish_at {
            if now >= finish {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            return;
        }
        if now >= self.next_due && self.idx < self.steps.len() {
            {
                // Evaluación de la condición de espera (si existe) antes de ejecutar el paso.
                let ready = {
                    let step = &self.steps[self.idx];
                    match &step.wait {
                        None => true,
                        Some(wait_fn) => {
                            if wait_fn(&self.app) {
                                true
                            } else {
                                let started = *self.wait_started.get_or_insert(now);
                                let elapsed_ms = (now - started) * 1000.0;
                                if elapsed_ms >= step.max_wait_ms as f64 {
                                    println!("AUTO_WAIT_TIMEOUT {:.2}s {}", now, step.label);
                                    true
                                } else {
                                    false
                                }
                            }
                        }
                    }
                };
                if !ready {
                    ctx.request_repaint_after(Duration::from_millis(80));
                    return;
                }
                self.wait_started = None;
                let mut step = std::mem::replace(
                    &mut self.steps[self.idx],
                    Step {
                        delay_ms: 0,
                        label: "",
                        run: Box::new(|_, _| {}),
                        wait: None,
                        max_wait_ms: 0,
                    },
                );
                println!("AUTO_STEP {:.2}s {}", now, step.label);
                (step.run)(&mut self.app, ctx);
                self.idx += 1;
                let next_delay = if self.idx < self.steps.len() {
                    self.steps[self.idx].delay_ms
                } else {
                    0
                };
                self.next_due = now + next_delay as f64 / 1000.0;
                if self.idx >= self.steps.len() {
                    self.finish_at = Some(now + 3.0);
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
        }
        if self.finish_at.is_none() {
            let wait = (self.next_due - now).max(0.01);
            ctx.request_repaint_after(Duration::from_secs_f64(wait.min(0.2)));
        }
    }
}

impl eframe::App for Auto {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.tick(ctx);
        App::logic(&mut self.app, ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        App::ui(&mut self.app, ui, frame);
    }

    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        App::on_exit(&mut self.app, gl);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }
}
