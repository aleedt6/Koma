//! Carga de tiempos de salto de AniSkip con caché local en SQLite, comprobación de
//! numeración entre temporadas y tolerancia total a fallos (nunca bloquea la reproducción).

use crate::database::Database;
use crate::models::{map_episode_with_rules, validate_skip_intervals, RelationRule, SkipInterval};
use crate::providers::ProviderHub;
use std::sync::Arc;

/// Los tiempos de AniSkip son estables; se refrescan semanalmente.
pub const SKIP_TTL_SECS: i64 = 7 * 24 * 3600;
/// Las reglas de relación entre temporadas cambian muy rara vez.
pub const RULES_TTL_SECS: i64 = 30 * 24 * 3600;

/// Clave de caché: proveedor + versión del algoritmo + MAL id + episodio + duración redondeada.
pub fn skip_cache_key(mal_id: i64, episode: i32, episode_length: f64) -> String {
    let len = if episode_length.is_finite() {
        episode_length.max(0.0).round() as i64
    } else {
        0
    };
    format!("v2:{mal_id}:{episode}:{len}")
}

/// Resuelve los intervalos saltables de un episodio:
/// 1. Caché local (7 días).
/// 2. Consulta directa a AniSkip si la numeración del proveedor es compatible con la de MAL
///    (el episodio no supera el total validado de MAL).
/// 3. Si no hay resultados, aplica reglas de relación de AniSkip (episodios que continúan la
///    numeración de otra temporada) y consulta el MAL id/episodio redirigidos.
/// 4. Valida los intervalos contra la duración real antes de devolverlos.
///
/// Nunca devuelve tiempos inventados: ante cualquier fallo devuelve error o lista vacía.
pub async fn load_skip_times(
    providers: &ProviderHub,
    db: &Arc<Database>,
    mal_id: i64,
    episode: i32,
    episode_length: f64,
    mal_episode_count: Option<i32>,
) -> Result<Vec<SkipInterval>, String> {
    if mal_id <= 0 || episode < 1 || !episode_length.is_finite() || episode_length < 10.0 {
        return Ok(Vec::new());
    }
    let key = skip_cache_key(mal_id, episode, episode_length);
    if let Some(json) = db.skip_cache_get(&key, Some(SKIP_TTL_SECS)) {
        if let Ok(cached) = serde_json::from_str::<Vec<SkipInterval>>(&json) {
            return Ok(cached);
        }
    }

    let mut fetched_ok = true;
    // Comprobación de numeración: si MAL declara menos episodios que el número actual, este
    // episodio no pertenece a la numeración directa de ese MAL id; se intentará con reglas.
    let direct_allowed = mal_episode_count.map(|n| episode <= n).unwrap_or(true);
    let mut intervals: Vec<SkipInterval> = if direct_allowed {
        match providers
            .skips
            .skip_times(mal_id, episode, episode_length)
            .await
        {
            Ok(v) => v,
            Err(e) => {
                tracing::debug!("AniSkip directo no disponible ({mal_id}/{episode}): {e}");
                fetched_ok = false;
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };

    if intervals.is_empty() {
        let rules: Vec<RelationRule> = match db
            .skip_rules_get(mal_id, Some(RULES_TTL_SECS))
            .and_then(|json| serde_json::from_str::<Vec<RelationRule>>(&json).ok())
        {
            Some(r) => r,
            None => match providers.skips.relation_rules(mal_id).await {
                Ok(r) => {
                    if let Ok(json) = serde_json::to_string(&r) {
                        let _ = db.skip_rules_put(mal_id, &json);
                    }
                    r
                }
                Err(e) => {
                    tracing::debug!("reglas de relación de AniSkip no disponibles ({mal_id}): {e}");
                    Vec::new()
                }
            },
        };
        if let Some((target_mal, target_ep)) = map_episode_with_rules(&rules, episode) {
            tracing::debug!(
                "AniSkip: episodio {episode} de MAL {mal_id} redirigido a MAL {target_mal}/{target_ep}"
            );
            match providers
                .skips
                .skip_times(target_mal, target_ep, episode_length)
                .await
            {
                Ok(v) => intervals = v,
                Err(e) => {
                    tracing::debug!("AniSkip redirigido no disponible: {e}");
                    fetched_ok = false;
                }
            }
        }
    }

    let validated = validate_skip_intervals(intervals, episode_length);
    // Solo se cachea un resultado obtenido con éxito (incluido "sin datos").
    if fetched_ok {
        if let Ok(json) = serde_json::to_string(&validated) {
            let _ = db.skip_cache_put(&key, &json);
        }
    }
    Ok(validated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clave_de_cache_estable_por_duracion_redondeada() {
        assert_eq!(skip_cache_key(52991, 1, 1559.6), "v2:52991:1:1560");
        assert_eq!(skip_cache_key(52991, 1, 1560.0), "v2:52991:1:1560");
        assert_ne!(skip_cache_key(52991, 2, 1560.0), "v2:52991:1:1560");
    }
}
