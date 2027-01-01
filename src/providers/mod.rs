//! Arquitectura modular de proveedores. Cada responsabilidad se puede sustituir sin
//! tocar el resto de la aplicación: catálogo, episodios, metadatos, streams e imágenes.

pub mod anilist;
pub mod animeav1;
pub mod aniskip;
pub mod streams;
pub mod stremio;

use crate::core::errors::PResult;
use crate::models::{
    AniMeta, AnimeDetail, Embed, EpisodeRef, EpisodeRelease, EpisodeSources, RelationRule,
    ResolvedStream, SearchPage, SkipInterval,
};
use async_trait::async_trait;
use std::sync::Arc;

/// Consulta de catálogo/exploración (parámetros reales del catálogo de AnimeAV1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CatalogQuery {
    pub search: String,
    pub genre: String,
    pub category: String,
    pub status: String,
    pub min_year: Option<i32>,
    pub max_year: Option<i32>,
    /// default | score | popular | title | latest_added | latest_released
    pub order: String,
    pub page: u32,
}

/// Resultado de búsqueda por texto en el proveedor de metadatos (para títulos alternativos).
#[derive(Debug, Clone, PartialEq)]
pub struct MetaSearchHit {
    pub mal_id: i64,
    pub romaji: Option<String>,
    pub english: Option<String>,
}

#[async_trait]
pub trait CatalogProvider: Send + Sync {
    async fn catalog_page(&self, query: &CatalogQuery) -> PResult<SearchPage>;
    async fn search(&self, text: &str, page: u32) -> PResult<SearchPage>;
    async fn latest_episodes(&self) -> PResult<Vec<EpisodeRelease>>;
}

#[async_trait]
pub trait EpisodeProvider: Send + Sync {
    async fn detail(&self, slug: &str) -> PResult<AnimeDetail>;
    async fn episode_sources(&self, slug: &str, episode: i32) -> PResult<EpisodeSources>;
}

#[async_trait]
pub trait MetadataProvider: Send + Sync {
    /// Devuelve metadatos complementarios ya validados contra la ficha principal.
    async fn metadata_for(&self, detail: &AnimeDetail) -> PResult<Option<AniMeta>>;

    /// Busca obras por texto (romaji/inglés) y devuelve sus `malId` para enlazarlas con
    /// el catálogo principal. Nunca se usa para inventar datos de la ficha.
    async fn search_hits(&self, query: &str, limit: u32) -> PResult<Vec<MetaSearchHit>>;

    /// Metadatos para una ficha sin `malId` (proveedores externos), buscando por título y
    /// validando año, formato y episodios antes de aceptarlos. Por defecto no hace nada.
    async fn metadata_by_title(&self, _detail: &AnimeDetail) -> PResult<Option<AniMeta>> {
        Ok(None)
    }
}

#[async_trait]
pub trait StreamProvider: Send + Sync {
    async fn resolve(&self, embed: &Embed) -> PResult<ResolvedStream>;
}

#[async_trait]
pub trait ImageProvider: Send + Sync {
    async fn fetch_image(&self, url: &str) -> PResult<Vec<u8>>;
}

/// Proveedor de intervalos saltables (AniSkip): openings, endings y recapitulaciones.
#[async_trait]
pub trait SkipProvider: Send + Sync {
    /// Tiempos reales para `(mal_id, episodio)` según la duración del vídeo. Un episodio sin
    /// datos devuelve `Ok(vec![])` (nunca tiempos inventados).
    async fn skip_times(
        &self,
        mal_id: i64,
        episode: i32,
        episode_length: f64,
    ) -> PResult<Vec<SkipInterval>>;

    /// Reglas de redirección de numeración entre temporadas de MyAnimeList.
    async fn relation_rules(&self, mal_id: i64) -> PResult<Vec<RelationRule>>;
}

/// Implementación de `ImageProvider` sobre el cliente HTTP compartido.
pub struct HttpImageProvider {
    pub http: crate::services::network::HttpClient,
    pub max_bytes: usize,
}

#[async_trait]
impl ImageProvider for HttpImageProvider {
    async fn fetch_image(&self, url: &str) -> PResult<Vec<u8>> {
        self.http.fetch_bytes(url, None, self.max_bytes).await
    }
}

/// Conjunto de proveedores intercambiables que usa la aplicación.
#[derive(Clone)]
pub struct ProviderHub {
    pub catalog: Arc<dyn CatalogProvider>,
    pub episodes: Arc<dyn EpisodeProvider>,
    pub metadata: Arc<dyn MetadataProvider>,
    pub streams: Arc<dyn StreamProvider>,
    pub images: Arc<dyn ImageProvider>,
    pub skips: Arc<dyn SkipProvider>,
    pub stremio: Arc<stremio::StremioAddon>,
}

impl ProviderHub {
    pub fn new(http: crate::services::network::HttpClient) -> Self {
        let animeav1 = Arc::new(animeav1::AnimeAv1Provider::new(http.clone()));
        let anilist = Arc::new(anilist::AniListProvider::new(http.clone()));
        let streams = Arc::new(streams::EmbedStreamProvider::new(http.clone()));
        let skips = Arc::new(aniskip::AniSkipProvider::new(http.clone()));
        let stremio = Arc::new(stremio::StremioAddon::new(http.clone()));
        let images = Arc::new(HttpImageProvider {
            http,
            max_bytes: 16 * 1024 * 1024,
        });
        Self {
            catalog: animeav1.clone(),
            episodes: animeav1,
            metadata: anilist,
            streams,
            images,
            skips,
            stremio,
        }
    }

    /// Episodios ordenados de la ficha.
    pub fn sorted_episodes(detail: &AnimeDetail) -> Vec<EpisodeRef> {
        detail.sorted_episodes()
    }
}
