//! Sonda manual de libmpv: carga una URL y muestra eventos/registro de mpv.
//! Uso: cargo run --example mpv_probe -- <url> [clave=valor ...]

use animeplayer::player::mpv::{Mpv, MpvEventKind};
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(url) = args.first() else {
        eprintln!("uso: mpv_probe <url> [opcion=valor ...]");
        return;
    };
    let mpv = match Mpv::new(false) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("no se pudo crear mpv: {e}");
            return;
        }
    };
    let _ = mpv.set_property_string("vo", "null");
    let _ = mpv.set_property_string("ao", "null");
    let _ = mpv.set_property_string("hwdec", "no");
    let _ = mpv.request_log_messages("info");
    for opt in args.iter().skip(1) {
        if let Some((k, v)) = opt.split_once('=') {
            match mpv.set_property_string(k, v) {
                Ok(()) => println!("opción {k}={v} aplicada"),
                Err(e) => println!("opción {k}={v} rechazada: {e}"),
            }
        }
    }
    if let Err(e) = mpv.command(&["loadfile", url, "replace"]) {
        println!("loadfile falló: {e}");
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        for ev in mpv.drain_events() {
            match ev {
                MpvEventKind::Log {
                    prefix,
                    level,
                    text,
                } => println!("[{level}] {prefix}: {text}"),
                MpvEventKind::FileLoaded => {
                    println!("FILE_LOADED t={:.2}s", start.elapsed().as_secs_f32());
                    println!(
                        "  video-format={:?}",
                        mpv.get_property_string("video-format")
                    );
                    println!(
                        "  dwidth={:?} dheight={:?}",
                        mpv.get_i64("dwidth"),
                        mpv.get_i64("dheight")
                    );
                    println!("  duration={:?}", mpv.get_f64("duration"));
                }
                MpvEventKind::EndFile { reason, error } => {
                    println!("END_FILE reason={reason} error={error}");
                }
                MpvEventKind::PlaybackRestart => println!("PLAYBACK_RESTART"),
                MpvEventKind::StartFile => println!("START_FILE"),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    println!(
        "time-pos={:?} path={:?}",
        mpv.get_f64("time-pos"),
        mpv.get_property_string("path")
    );
    drop(mpv);
}
