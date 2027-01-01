//! Puntuación dinámica de fuentes multimedia y preferencias de idioma/calidad.
//!
//! Combina las preferencias del usuario con estadísticas locales de reproducción
//! (`server_stats`). Las fuentes nuevas sin historial reciben una puntuación neutra
//! para no penalizarlas frente a servidores con pocas muestras.

use crate::database::ServerStatRow;
use crate::models::Embed;
use crate::providers::streams::{classify, ServerKind};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy)]
pub struct RankPrefs<'a> {
    /// Idioma preferido: ""/"auto" (según `prefer_dub_legacy`), sub, latino, castellano,
    /// original o dub.
    pub audio_language: &'a str,
    /// Si es `false`, se descartan las fuentes de otro idioma cuando el preferido no es auto.
    pub accept_other_audio: bool,
    pub preferred_quality: &'a str,
    pub preferred_server: &'a str,
    /// Compatibilidad con el ajuste histórico `prefer_dub` (Subtitulado/Doblado).
    pub prefer_dub_legacy: bool,
}

/// Separa `proveedor` y `servidor` del nombre visible de un embed.
/// Los embeds nativos sin prefijo se atribuyen a `animeav1`.
pub fn provider_server_key(embed: &Embed) -> (String, String) {
    let name = embed.name.trim();
    if let Some((provider, server)) = name.split_once(" · ") {
        return (provider.trim().to_string(), server.trim().to_string());
    }
    ("animeav1".to_string(), name.to_string())
}

pub fn desired_language(prefs: &RankPrefs) -> String {
    match prefs.audio_language.trim() {
        "" | "auto" => {
            if prefs.prefer_dub_legacy {
                "dub".to_string()
            } else {
                "sub".to_string()
            }
        }
        other => other.to_string(),
    }
}

fn audio_rank(language: &str, desired: &str) -> u8 {
    let lang = language.trim().to_ascii_lowercase();
    match desired {
        "latino" => match lang.as_str() {
            "latino" => 0,
            "dub" | "castellano" => 1,
            _ => 2,
        },
        "castellano" => match lang.as_str() {
            "castellano" => 0,
            "dub" | "latino" => 1,
            _ => 2,
        },
        "dub" => match lang.as_str() {
            "dub" | "latino" | "castellano" => 0,
            _ => 1,
        },
        "original" => match lang.as_str() {
            "original" | "sub" | "" => 0,
            _ => 2,
        },
        // Subtitulado (preferencia por defecto).
        _ => match lang.as_str() {
            "sub" | "original" | "" => 0,
            _ => 1,
        },
    }
}

fn quality_points(quality: &str) -> f32 {
    match quality.trim().to_ascii_lowercase().as_str() {
        "2160p" => 25.0,
        "1440p" => 22.0,
        "1080p" => 20.0,
        "720p" => 14.0,
        "480p" => 8.0,
        _ => 12.0,
    }
}

fn quality_rank(embed_quality: &str, preferred: &str) -> u8 {
    let preferred = preferred.trim().to_ascii_lowercase();
    if preferred.is_empty() || preferred == "auto" {
        return 0;
    }
    let q = embed_quality.trim().to_ascii_lowercase();
    if q.is_empty() {
        1
    } else if q == preferred {
        0
    } else {
        2
    }
}

fn server_pref_rank(embed: &Embed, preferred_server: &str) -> u8 {
    let preferred = preferred_server.trim().to_ascii_lowercase();
    if preferred.is_empty() || preferred == "auto" {
        return 0;
    }
    let kind = classify(embed);
    if kind.pref_key().eq_ignore_ascii_case(&preferred)
        || embed.name.to_ascii_lowercase().contains(&preferred)
    {
        0
    } else {
        1
    }
}

/// Puntuación 0-100 de una fuente (sin preferencia de usuario):
/// estabilidad 30, calidad 25, velocidad de inicio 15, transferencia/buffering 15,
/// interrupciones 10 y hasta 5 de recencia. Las fuentes nuevas parten de ~55.
pub fn server_score(stat: Option<&ServerStatRow>, quality: &str, now: i64) -> f32 {
    let quality_pts = quality_points(quality);
    let Some(s) = stat else {
        // Fuente nueva: neutra (15 + 7.5 + 7.5 + 5 = 35 de historial + calidad).
        return (quality_pts + 35.0).clamp(0.0, 100.0);
    };
    let outcomes = (s.successes + s.errors).max(0) as f32;
    let success_rate = if outcomes > 0.0 {
        (s.successes as f32 / outcomes).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let last_activity = match (s.last_success_at, s.last_error_at) {
        (Some(ok), Some(err)) => Some(ok.max(err)),
        (Some(ok), None) => Some(ok),
        (None, Some(err)) => Some(err),
        (None, None) => None,
    };
    let recency = last_activity
        .map(|t| {
            let age_days = ((now - t).max(0) as f32) / 86_400.0;
            if age_days <= 7.0 {
                1.0
            } else if age_days <= 30.0 {
                0.85
            } else {
                0.65
            }
        })
        .unwrap_or(0.6);
    let mut stability = 30.0 * success_rate * recency;
    // Un error posterior a la última reproducción correcta reciente resta confianza.
    if let (Some(ok), Some(err)) = (s.last_success_at, s.last_error_at) {
        if err > ok {
            stability = (stability - 4.0).max(0.0);
        }
    }
    let startup = match s.avg_startup_ms {
        Some(ms) => (1.0 - (ms - 800.0).max(0.0) / 7200.0).clamp(0.0, 1.0) as f32,
        None => 0.5,
    };
    let transfer = match s.avg_buffering_ms {
        Some(ms) => (1.0 - ms / 5000.0).clamp(0.0, 1.0) as f32,
        None => 0.5,
    };
    let total_events = (s.successes + s.errors + s.interruptions).max(1) as f32;
    let interruption_rate = (s.interruptions as f32 / total_events).clamp(0.0, 1.0);
    let interruption_pts = (1.0 - interruption_rate) * 10.0;
    let recency_pts = match s.last_success_at {
        Some(ok) if s.last_error_at.map(|e| ok > e).unwrap_or(true) => {
            let age_days = ((now - ok).max(0) as f32) / 86_400.0;
            (1.0 - age_days / 30.0).clamp(0.0, 1.0) * 5.0
        }
        _ => 0.0,
    };
    (stability + quality_pts + startup * 15.0 + transfer * 15.0 + interruption_pts + recency_pts)
        .clamp(0.0, 100.0)
}

/// Filtra fuentes no soportadas y las ordena por idioma preferido, calidad, servidor
/// preferido, puntuación histórica y orden original (estable).
pub fn rank_candidates(
    embeds: &[Embed],
    prefs: &RankPrefs,
    stats: &HashMap<(String, String), ServerStatRow>,
    now: i64,
) -> Vec<Embed> {
    let desired = desired_language(prefs);
    let mut rows: Vec<(u8, u8, u8, f32, usize, Embed)> = Vec::new();
    for (idx, embed) in embeds.iter().enumerate() {
        let kind = classify(embed);
        if kind == ServerKind::Unsupported {
            continue;
        }
        let lang = embed.effective_language();
        let a_rank = audio_rank(lang, &desired);
        if !prefs.accept_other_audio && a_rank > 0 {
            continue;
        }
        let q_rank = quality_rank(&embed.quality, prefs.preferred_quality);
        let p_rank = server_pref_rank(embed, prefs.preferred_server);
        let (provider, server) = provider_server_key(embed);
        let stat = stats.get(&(provider, server));
        let mut score = server_score(stat, &embed.quality, now);
        if p_rank == 0 && !prefs.preferred_server.eq_ignore_ascii_case("auto") {
            score = (score + 5.0).clamp(0.0, 100.0);
        }
        rows.push((a_rank, q_rank, p_rank, score, idx, embed.clone()));
    }
    rows.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.cmp(&b.1))
            .then(a.2.cmp(&b.2))
            .then_with(|| b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal))
            .then(a.4.cmp(&b.4))
    });
    rows.into_iter().map(|r| r.5).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn embed(name: &str, url: &str, audio: &str, language: &str, quality: &str) -> Embed {
        Embed {
            name: name.into(),
            url: url.into(),
            audio: audio.into(),
            direct: false,
            referer: None,
            user_agent: None,
            language: language.into(),
            quality: quality.into(),
        }
    }

    fn stat(provider: &str, server: &str, ok: i64, errors: i64, startup: f64) -> ServerStatRow {
        ServerStatRow {
            provider: provider.into(),
            server: server.into(),
            attempts: ok + errors,
            successes: ok,
            errors,
            interruptions: 0,
            avg_startup_ms: Some(startup),
            avg_buffering_ms: Some(100.0),
            resolutions: vec!["1080p".into()],
            last_success_at: Some(1_000_000),
            last_error_at: None,
        }
    }

    #[test]
    fn clave_proveedor_servidor_desde_nombre() {
        assert_eq!(
            provider_server_key(&embed(
                "TioAnime · YourUpload",
                "https://cdn.example/video.mp4",
                "SUB",
                "sub",
                ""
            )),
            ("TioAnime".into(), "YourUpload".into())
        );
        assert_eq!(
            provider_server_key(&embed(
                "MP4Upload",
                "https://www.mp4upload.com/embed-x.html",
                "SUB",
                "sub",
                ""
            )),
            ("animeav1".into(), "MP4Upload".into())
        );
    }

    #[test]
    fn fuente_nueva_no_se_penaliza_frente_a_historial_regular() {
        let now = 1_000_100;
        let fresh = server_score(None, "1080p", now);
        let mut mediocre_stat = stat("a", "b", 1, 4, 7000.0);
        mediocre_stat.avg_buffering_ms = Some(4000.0);
        let mediocre = server_score(Some(&mediocre_stat), "1080p", now);
        let good = server_score(Some(&stat("a", "c", 10, 0, 900.0)), "1080p", now);
        assert!(fresh > 40.0 && fresh < 70.0, "fresh={fresh}");
        assert!(good > mediocre + 20.0, "good={good} mediocre={mediocre}");
        assert!(fresh > mediocre);
    }

    #[test]
    fn idioma_preferido_manda_y_filtra_si_no_se_acepta_otro() {
        let embeds = vec![
            embed(
                "AnimeAV1 · MP4Upload",
                "https://a1.mp4upload.com/video.mp4",
                "SUB",
                "sub",
                "",
            ),
            embed(
                "Latanime · MP4Upload",
                "https://a2.mp4upload.com/video.mp4",
                "DUB",
                "latino",
                "",
            ),
            embed(
                "Latanime · YourUpload",
                "https://vidcache.net/video.mp4",
                "DUB",
                "castellano",
                "",
            ),
        ];
        let stats = HashMap::new();
        let prefs = RankPrefs {
            audio_language: "latino",
            accept_other_audio: true,
            preferred_quality: "auto",
            preferred_server: "auto",
            prefer_dub_legacy: false,
        };
        let ranked = rank_candidates(&embeds, &prefs, &stats, 1_000_100);
        assert_eq!(ranked[0].language, "latino");
        assert_eq!(ranked[1].language, "castellano");
        assert_eq!(ranked[2].language, "sub");

        let strict = RankPrefs {
            accept_other_audio: false,
            ..prefs
        };
        let only = rank_candidates(&embeds, &strict, &stats, 1_000_100);
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].language, "latino");
    }

    #[test]
    fn fuente_automatica_descarta_no_compatibles_y_elige_una_reproducible() {
        let embeds = vec![
            embed("Voe", "https://voe.sx/e/abc", "SUB", "sub", ""),
            embed(
                "AnimeAV1 · MP4Upload",
                "https://a1.mp4upload.com/video.mp4",
                "SUB",
                "sub",
                "1080p",
            ),
            embed(
                "TioAnime · YourUpload",
                "https://vidcache.net/video.mp4",
                "DUB",
                "latino",
                "720p",
            ),
        ];
        let prefs = RankPrefs {
            audio_language: "auto",
            accept_other_audio: true,
            preferred_quality: "auto",
            preferred_server: "auto",
            prefer_dub_legacy: false,
        };
        let ranked = rank_candidates(&embeds, &prefs, &HashMap::new(), 1_000_100);
        assert!(ranked.iter().all(|e| e.name != "Voe"));
        // La preferencia automática (SUB por defecto) elige la fuente subtitulada.
        assert_eq!(ranked[0].name, "AnimeAV1 · MP4Upload");
    }

    #[test]
    fn calidad_y_servidor_preferido_ordenan_primero() {
        let embeds = vec![
            embed(
                "AnimeAV1 · YourUpload",
                "https://vidcache.net/video.mp4",
                "SUB",
                "sub",
                "1080p",
            ),
            embed(
                "AnimeAV1 · MP4Upload",
                "https://a1.mp4upload.com/video.mp4",
                "SUB",
                "sub",
                "720p",
            ),
            embed(
                "TioAnime · MP4Upload",
                "https://a2.mp4upload.com/video.mp4",
                "SUB",
                "sub",
                "1080p",
            ),
        ];
        let stats = HashMap::new();
        let prefs = RankPrefs {
            audio_language: "sub",
            accept_other_audio: true,
            preferred_quality: "1080p",
            preferred_server: "YourUpload",
            prefer_dub_legacy: false,
        };
        let ranked = rank_candidates(&embeds, &prefs, &stats, 1_000_100);
        assert_eq!(ranked[0].name, "AnimeAV1 · YourUpload");
        assert_eq!(ranked[1].quality, "1080p");
    }
}
