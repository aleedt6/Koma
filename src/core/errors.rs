//! Errores del proveedor y de la capa de red, con mensajes en español listos para la UI.

use thiserror::Error;

#[derive(Debug, Clone, Error)]
pub enum ProviderError {
    #[error("No se pudo conectar con el servidor. Comprueba tu conexión a Internet.")]
    Network(String),

    #[error("El servidor tardó demasiado en responder. Inténtalo de nuevo.")]
    Timeout,

    #[error("No se encontró el contenido solicitado (código {status}).")]
    NotFound { status: u16 },

    #[error("El servidor respondió con un error ({status}): {message}")]
    Api { status: u16, message: String },

    #[error("La respuesta del servidor no tiene el formato esperado.")]
    Parse(String),

    #[error("El servidor no ofrece una fuente reproducible para este episodio.")]
    NoSource,

    #[error("Este servidor no se puede reproducir de forma nativa: {0}")]
    Unsupported(String),

    #[error("{0}")]
    Other(String),
}

impl ProviderError {
    pub fn is_not_found(&self) -> bool {
        matches!(self, ProviderError::NotFound { .. })
    }
}

pub type PResult<T> = Result<T, ProviderError>;
