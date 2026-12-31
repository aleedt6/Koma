//! Intervalos de contenido saltable (openings, endings, recapitulaciones) obtenidos de
//! AniSkip. Los tiempos son siempre datos reales del proveedor, nunca inventados.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipKind {
    Opening,
    Ending,
    Recap,
}

impl SkipKind {
    /// Texto del botón flotante contextual.
    pub fn button_label(self) -> &'static str {
        match self {
            SkipKind::Opening => "Saltar opening",
            SkipKind::Ending => "Saltar ending",
            SkipKind::Recap => "Saltar resumen",
        }
    }

    /// Texto para avisos breves ("Opening saltado").
    pub fn skipped_label(self) -> &'static str {
        match self {
            SkipKind::Opening => "Opening saltado",
            SkipKind::Ending => "Ending saltado",
            SkipKind::Recap => "Resumen saltado",
        }
    }

    /// Traduce los tipos reales de AniSkip (`op`, `ed`, `mixed-op`, `mixed-ed`, `recap`).
    pub fn from_api(kind: &str) -> Option<SkipKind> {
        match kind.trim().to_ascii_lowercase().as_str() {
            "op" | "mixed-op" => Some(SkipKind::Opening),
            "ed" | "mixed-ed" => Some(SkipKind::Ending),
            "recap" => Some(SkipKind::Recap),
            _ => None,
        }
    }

    pub fn api_types() -> &'static [&'static str] {
        &["op", "ed", "mixed-op", "mixed-ed", "recap"]
    }
}

/// Intervalo `[start, end)` en segundos dentro del episodio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkipInterval {
    #[serde(default)]
    pub id: String,
    pub kind: SkipKind,
    pub start: f64,
    pub end: f64,
}

impl SkipInterval {
    pub fn duration(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }

    pub fn contains(&self, seconds: f64) -> bool {
        seconds >= self.start && seconds < self.end
    }
}

/// Resultado validado de una consulta a AniSkip.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SkipFetchResult {
    pub found: bool,
    pub intervals: Vec<SkipInterval>,
}

/// Regla de redirección de numeración entre temporadas de MyAnimeList
/// (`/v2/relation-rules/{malId}`): los episodios `from_start..=from_end` de este anime
/// equivalen a `to_start..=to_end` del anime `to_mal_id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RelationRule {
    pub from_start: f64,
    pub from_end: f64,
    pub to_mal_id: i64,
    pub to_start: f64,
    pub to_end: f64,
}

/// Valida y normaliza los intervalos recibidos de AniSkip contra la duración real del vídeo.
///
/// Descarta intervalos con tiempos no finitos, invertidos, demasiado cortos, fuera del
/// episodio o incompatibles con la duración (más de 5 s por encima). Los finales que se
/// pasan ligeramente de la duración (redondeo del proveedor) se recortan a la duración.
pub fn validate_skip_intervals(raw: Vec<SkipInterval>, episode_length: f64) -> Vec<SkipInterval> {
    if !episode_length.is_finite() || episode_length < 10.0 {
        return Vec::new();
    }
    let mut out: Vec<SkipInterval> = Vec::new();
    for mut iv in raw {
        if !iv.start.is_finite() || !iv.end.is_finite() {
            continue;
        }
        if iv.start < 0.0 {
            iv.start = 0.0;
        }
        if iv.end <= iv.start || iv.start >= episode_length - 0.5 {
            continue;
        }
        // Un final muy posterior a la duración indica datos de otro episodio/versión.
        if iv.end > episode_length + 5.0 {
            continue;
        }
        if iv.end > episode_length {
            iv.end = episode_length;
        }
        if iv.end - iv.start < 2.0 {
            continue;
        }
        if iv.id.trim().is_empty() {
            iv.id = format!("{:?}:{:.3}:{:.3}", iv.kind, iv.start, iv.end);
        }
        // Descarta duplicados exactos (misma categoría e intervalo con < 0.25 s de diferencia).
        let duplicate = out.iter().any(|o| {
            o.kind == iv.kind && (o.start - iv.start).abs() < 0.25 && (o.end - iv.end).abs() < 0.25
        });
        if !duplicate {
            out.push(iv);
        }
    }
    out.sort_by(|a, b| {
        a.start
            .partial_cmp(&b.start)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a.end
                    .partial_cmp(&b.end)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });
    out.truncate(24);
    out
}

/// Aplica una regla de relación: `(mal_id_destino, episodio_destino)` si el episodio del
/// proveedor cae en un rango redirigido.
pub fn map_episode_with_rules(rules: &[RelationRule], episode: i32) -> Option<(i64, i32)> {
    let ep = episode as f64;
    for rule in rules {
        if ep >= rule.from_start && ep <= rule.from_end {
            let offset = ep - rule.from_start;
            let mapped = rule.to_start + offset;
            if mapped >= 1.0 && mapped <= rule.to_end + 0.001 {
                let target_ep = mapped.round() as i32;
                if target_ep >= 1 {
                    return Some((rule.to_mal_id, target_ep));
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iv(kind: SkipKind, start: f64, end: f64) -> SkipInterval {
        SkipInterval {
            id: String::new(),
            kind,
            start,
            end,
        }
    }

    #[test]
    fn traduce_tipos_de_aniskip() {
        assert_eq!(SkipKind::from_api("op"), Some(SkipKind::Opening));
        assert_eq!(SkipKind::from_api("mixed-op"), Some(SkipKind::Opening));
        assert_eq!(SkipKind::from_api("ed"), Some(SkipKind::Ending));
        assert_eq!(SkipKind::from_api("mixed-ed"), Some(SkipKind::Ending));
        assert_eq!(SkipKind::from_api("recap"), Some(SkipKind::Recap));
        assert_eq!(SkipKind::from_api("otro"), None);
    }

    #[test]
    fn valida_intervalos_reales() {
        // Respuesta real de Frieren ep. 1 (duración 1559.95 s): op 3.221–93.221, ed 1460–1560.
        let raw = vec![
            iv(SkipKind::Opening, 3.221, 93.221),
            iv(SkipKind::Ending, 1460.0, 1560.0),
        ];
        let out = validate_skip_intervals(raw, 1559.95);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].kind, SkipKind::Opening);
        assert!((out[0].end - 93.221).abs() < 1e-6);
        // El final del ending se recorta a la duración real.
        assert!((out[1].end - 1559.95).abs() < 1e-6);
        assert!(!out[0].id.is_empty());
    }

    #[test]
    fn descarta_intervalos_invalidos() {
        let raw = vec![
            iv(SkipKind::Opening, -5.0, 10.0), // inicio negativo → se recorta a 0, válido
            iv(SkipKind::Opening, 50.0, 40.0), // invertido → fuera
            iv(SkipKind::Ending, 2000.0, 2100.0), // fuera del episodio → fuera
            iv(SkipKind::Ending, 1400.0, 1700.0), // incompatible con duración (1400 s) → fuera
            iv(SkipKind::Recap, 10.0, 11.0),   // demasiado corto → fuera
            iv(SkipKind::Opening, f64::NAN, 30.0), // no finito → fuera
        ];
        let out = validate_skip_intervals(raw, 1400.0);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].start, 0.0);
        assert_eq!(out[0].end, 10.0);
    }

    #[test]
    fn elimina_duplicados() {
        let raw = vec![
            iv(SkipKind::Opening, 3.22, 93.22),
            iv(SkipKind::Opening, 3.25, 93.20),
            iv(SkipKind::Ending, 1460.0, 1560.0),
        ];
        let out = validate_skip_intervals(raw, 1560.0);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn aplica_reglas_de_relacion_reales() {
        let json = include_str!("../../tests/fixtures/aniskip_rules_16498.json");
        let rules = crate::providers::aniskip::parse_relation_rules(json).unwrap();
        assert_eq!(rules.len(), 5);
        assert_eq!(map_episode_with_rules(&rules, 25), None);
        assert_eq!(map_episode_with_rules(&rules, 26), Some((25777, 1)));
        assert_eq!(map_episode_with_rules(&rules, 37), Some((25777, 12)));
        assert_eq!(map_episode_with_rules(&rules, 60), Some((40028, 1)));
        assert_eq!(map_episode_with_rules(&rules, 70), Some((40028, 11)));
        assert_eq!(map_episode_with_rules(&rules, 100), None);
    }
}
