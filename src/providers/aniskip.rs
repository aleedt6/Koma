//! Proveedor de tiempos de salto: AniSkip v2 (`https://api.aniskip.com/v2`).
//!
//! Endpoints verificados (2026-12-31):
//! - `GET /v2/skip-times/{animeId}/{episodeNumber}?types[]=op&types[]=ed&types[]=mixed-op&types[]=mixed-ed&types[]=recap&episodeLength=<segundos>`
//!   → `{ "found": true, "results": [{ "interval": { "startTime", "endTime" }, "skipType", "skipId", "episodeLength" }] }`
//!   (HTTP 404 con `found:false` cuando no hay datos).
//! - `GET /v2/relation-rules/{animeId}` → reglas que redirigen numeración de episodios entre
//!   temporadas de MyAnimeList (`from.start..end` → `to.malId`, `to.start..end`).
//!
//! `animeId` es el identificador de MyAnimeList (el mismo `malId` que entrega AnimeAV1).

use crate::core::errors::{PResult, ProviderError};
use crate::models::{
    validate_skip_intervals, RelationRule, SkipFetchResult, SkipInterval, SkipKind,
};
use crate::providers::SkipProvider;
use crate::services::network::HttpClient;
use async_trait::async_trait;
use serde::Deserialize;

pub const ANISKIP_BASE: &str = "https://api.aniskip.com";

#[derive(Clone)]
pub struct AniSkipProvider {
    http: HttpClient,
}

#[derive(Debug, Deserialize)]
struct SkipRawResponse {
    #[serde(default)]
    found: bool,
    #[serde(default)]
    results: Vec<SkipRawResult>,
}

#[derive(Debug, Deserialize)]
struct SkipRawResult {
    interval: SkipRawInterval,
    #[serde(rename = "skipType")]
    skip_type: String,
    #[serde(rename = "skipId", default)]
    skip_id: String,
}

#[derive(Debug, Deserialize)]
struct SkipRawInterval {
    #[serde(rename = "startTime")]
    start_time: f64,
    #[serde(rename = "endTime")]
    end_time: f64,
}

#[derive(Debug, Deserialize)]
struct RulesRawResponse {
    #[serde(default)]
    found: bool,
    #[serde(default)]
    rules: Vec<RuleRaw>,
}

#[derive(Debug, Deserialize)]
struct RuleRaw {
    from: RuleRangeRaw,
    to: RuleTargetRaw,
}

#[derive(Debug, Deserialize)]
struct RuleRangeRaw {
    start: f64,
    end: f64,
}

#[derive(Debug, Deserialize)]
struct RuleTargetRaw {
    #[serde(rename = "malId")]
    mal_id: i64,
    start: f64,
    end: f64,
}

/// Parsea y valida la respuesta de `skip-times` (expuesto para pruebas con fixtures reales).
pub fn parse_skip_times(json: &str, episode_length: f64) -> PResult<SkipFetchResult> {
    let raw: SkipRawResponse =
        serde_json::from_str(json).map_err(|e| ProviderError::Parse(e.to_string()))?;
    if !raw.found {
        return Ok(SkipFetchResult::default());
    }
    let mut intervals = Vec::new();
    for r in raw.results {
        let Some(kind) = SkipKind::from_api(&r.skip_type) else {
            continue; // tipo desconocido: se ignora en lugar de suponer
        };
        intervals.push(SkipInterval {
            id: r.skip_id,
            kind,
            start: r.interval.start_time,
            end: r.interval.end_time,
        });
    }
    let intervals = validate_skip_intervals(intervals, episode_length);
    Ok(SkipFetchResult {
        found: !intervals.is_empty(),
        intervals,
    })
}

/// Parsea la respuesta de `relation-rules` (expuesto para pruebas con fixtures reales).
pub fn parse_relation_rules(json: &str) -> PResult<Vec<RelationRule>> {
    let raw: RulesRawResponse =
        serde_json::from_str(json).map_err(|e| ProviderError::Parse(e.to_string()))?;
    if !raw.found {
        return Ok(Vec::new());
    }
    let mut rules = Vec::new();
    for r in raw.rules {
        if !r.from.start.is_finite()
            || !r.from.end.is_finite()
            || !r.to.start.is_finite()
            || !r.to.end.is_finite()
        {
            continue;
        }
        if r.from.end < r.from.start
            || r.to.end < r.to.start
            || r.to.mal_id <= 0
            || r.from.start < 0.0
        {
            continue;
        }
        rules.push(RelationRule {
            from_start: r.from.start,
            from_end: r.from.end,
            to_mal_id: r.to.mal_id,
            to_start: r.to.start,
            to_end: r.to.end,
        });
    }
    Ok(rules)
}

impl AniSkipProvider {
    pub fn new(http: HttpClient) -> Self {
        Self { http }
    }

    pub fn skip_times_url(mal_id: i64, episode: i32, episode_length: f64) -> String {
        let mut url = url::Url::parse(&format!("{ANISKIP_BASE}/v2/skip-times/{mal_id}/{episode}"))
            .expect("url base de AniSkip válida");
        {
            let mut pairs = url.query_pairs_mut();
            for t in SkipKind::api_types() {
                pairs.append_pair("types[]", t);
            }
            let len = if episode_length.is_finite() {
                episode_length.max(0.0).round() as i64
            } else {
                0
            };
            pairs.append_pair("episodeLength", &len.to_string());
        }
        url.to_string()
    }
}

#[async_trait]
impl SkipProvider for AniSkipProvider {
    async fn skip_times(
        &self,
        mal_id: i64,
        episode: i32,
        episode_length: f64,
    ) -> PResult<Vec<SkipInterval>> {
        let url = Self::skip_times_url(mal_id, episode, episode_length);
        match self
            .http
            .get_text(&url, &[("Accept", "application/json")])
            .await
        {
            Ok(text) => Ok(parse_skip_times(&text, episode_length)?.intervals),
            // 404 = sin datos para ese episodio (no es un error para el usuario).
            Err(ProviderError::NotFound { .. }) => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    async fn relation_rules(&self, mal_id: i64) -> PResult<Vec<RelationRule>> {
        let url = format!("{ANISKIP_BASE}/v2/relation-rules/{mal_id}");
        match self
            .http
            .get_text(&url, &[("Accept", "application/json")])
            .await
        {
            Ok(text) => parse_relation_rules(&text),
            Err(ProviderError::NotFound { .. }) => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn construye_url_con_tipos_y_duracion() {
        let url = AniSkipProvider::skip_times_url(52991, 1, 1559.6);
        assert!(url.starts_with("https://api.aniskip.com/v2/skip-times/52991/1?"));
        assert!(url.contains("types%5B%5D=op"));
        assert!(url.contains("types%5B%5D=ed"));
        assert!(url.contains("types%5B%5D=recap"));
        assert!(url.contains("episodeLength=1560"));
    }

    #[test]
    fn parsea_respuesta_real_de_frieren() {
        let json = include_str!("../../tests/fixtures/aniskip_frieren_1.json");
        let res = parse_skip_times(json, 1559.95).unwrap();
        assert!(res.found);
        assert_eq!(res.intervals.len(), 2);
        assert_eq!(res.intervals[0].kind, SkipKind::Opening);
        assert!((res.intervals[0].start - 3.221).abs() < 1e-6);
        assert!((res.intervals[0].end - 93.221).abs() < 1e-6);
        assert_eq!(res.intervals[1].kind, SkipKind::Ending);
        assert!((res.intervals[1].start - 1460.0).abs() < 1e-6);
        assert!(res.intervals[1].end <= 1559.95 + 1e-6);
    }

    #[test]
    fn respuesta_sin_resultados_no_es_error() {
        let res =
            parse_skip_times(r#"{"found":false,"results":[],"statusCode":404}"#, 1400.0).unwrap();
        assert!(!res.found);
        assert!(res.intervals.is_empty());
    }

    #[test]
    fn descarta_tipos_desconocidos_y_json_invalido() {
        let json = r#"{"found":true,"results":[
            {"interval":{"startTime":5,"endTime":95},"skipType":"op","skipId":"a"},
            {"interval":{"startTime":100,"endTime":110},"skipType":"preview","skipId":"b"}
        ]}"#;
        let res = parse_skip_times(json, 1400.0).unwrap();
        assert_eq!(res.intervals.len(), 1);
        assert!(parse_skip_times("no es json", 1400.0).is_err());
    }

    #[test]
    fn parsea_reglas_de_relacion_reales() {
        let json = include_str!("../../tests/fixtures/aniskip_rules_16498.json");
        let rules = parse_relation_rules(json).unwrap();
        assert_eq!(rules.len(), 5);
        assert_eq!(rules[0].to_mal_id, 25777);
    }
}
