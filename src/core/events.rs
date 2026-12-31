//! Eventos asíncronos hacia la interfaz (tareas Tokio → hilo de UI de egui).

use crate::models::{DetailBundle, Embed, ResolvedStream, SearchPage, SkipInterval};
use crate::services::home::HomeData;
use crate::services::update::UpdateInfo;
use std::sync::Arc;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

/// Enlace estable descubierto entre proveedores (`malId` ↔ slug de AnimeAV1).
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderLink {
    pub mal_id: i64,
    pub slug: String,
    pub anime_id: Option<i64>,
    pub title: String,
}

/// Resultado de una búsqueda: página principal + enlaces descubiertos por títulos alternativos.
#[derive(Debug, Clone)]
pub struct SearchOutcome {
    pub page: SearchPage,
    pub links: Vec<ProviderLink>,
}

#[derive(Debug)]
pub enum AppEvent {
    Home {
        result: Result<HomeData, String>,
    },
    Catalog {
        request_id: u64,
        page: u32,
        append: bool,
        result: Result<SearchOutcome, String>,
    },
    Detail {
        request_id: u64,
        slug: String,
        result: Result<DetailBundle, String>,
    },
    /// Reproducción directa de un episodio recién publicado (ficha obtenida en segundo plano).
    ExternalPlay {
        slug: String,
        episode: i32,
        result: Result<DetailBundle, String>,
    },
    StreamResolved {
        session_id: u64,
        attempt: u64,
        embed: Embed,
        result: Result<ResolvedStream, String>,
    },
    /// Embeds ordenados de un episodio (carga inicial o renovación de enlaces caducados).
    SourcesLoaded {
        session_id: u64,
        attempt: u64,
        result: Result<Vec<Embed>, String>,
    },
    /// Tiempos de salto de AniSkip para el episodio en reproducción.
    SkipTimes {
        session_id: u64,
        request_id: u64,
        result: Result<Vec<SkipInterval>, String>,
    },
    /// Metadatos (embeds) del siguiente episodio precargados durante la cuenta atrás.
    NextSources {
        slug: String,
        episode: i32,
        result: Result<Vec<Embed>, String>,
    },
    Image {
        url: String,
        result: Result<Arc<egui::ColorImage>, String>,
    },
    /// Resultado de comprobar si hay una versión nueva publicada en GitHub.
    UpdateChecked {
        manual: bool,
        result: Result<Option<UpdateInfo>, String>,
    },
    /// Progreso de descarga del instalador de la actualización.
    UpdateProgress {
        done: u64,
        total: u64,
    },
    /// Instalador descargado y verificado (SHA-256), listo para ejecutarse.
    UpdateReady {
        result: Result<std::path::PathBuf, String>,
    },
}

/// Emisor clonable que además despierta a egui para procesar el evento.
#[derive(Clone)]
pub struct EventBus {
    tx: UnboundedSender<AppEvent>,
    ctx: egui::Context,
}

impl EventBus {
    pub fn new(ctx: egui::Context) -> (Self, UnboundedReceiver<AppEvent>) {
        let (tx, rx) = unbounded_channel();
        (Self { tx, ctx }, rx)
    }

    pub fn send(&self, event: AppEvent) {
        if self.tx.send(event).is_ok() {
            self.ctx.request_repaint();
        }
    }
}
