//! Cliente HTTP compartido (pool de conexiones, timeouts, User-Agent de navegador).

use crate::core::errors::{PResult, ProviderError};
use serde::de::DeserializeOwned;
use std::time::Duration;

pub const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub const API_BASE: &str = "https://animeav1.ahmedrangel.com/api";
pub const SITE_BASE: &str = "https://animeav1.com";

#[derive(Clone)]
pub struct HttpClient {
    client: reqwest::Client,
}

impl HttpClient {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .user_agent(BROWSER_UA)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(8)
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { client }
    }

    pub fn raw(&self) -> &reqwest::Client {
        &self.client
    }

    fn map_err(e: reqwest::Error) -> ProviderError {
        if e.is_timeout() {
            ProviderError::Timeout
        } else if e.is_decode() {
            ProviderError::Parse(e.to_string())
        } else {
            ProviderError::Network(e.to_string())
        }
    }

    pub async fn get_text(&self, url: &str, headers: &[(&str, &str)]) -> PResult<String> {
        let mut req = self.client.get(url);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let resp = req.send().await.map_err(Self::map_err)?;
        let status = resp.status();
        if status.as_u16() == 404 {
            return Err(ProviderError::NotFound { status: 404 });
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ProviderError::Api {
                status: status.as_u16(),
                message: extract_api_message(&body),
            });
        }
        resp.text().await.map_err(Self::map_err)
    }

    pub async fn get_json<T: DeserializeOwned>(&self, url: &str) -> PResult<T> {
        let text = self
            .get_text(url, &[("Accept", "application/json")])
            .await?;
        serde_json::from_str(&text).map_err(|e| ProviderError::Parse(e.to_string()))
    }

    pub async fn post_json<B: serde::Serialize + Sync, T: DeserializeOwned>(
        &self,
        url: &str,
        body: &B,
    ) -> PResult<T> {
        let resp = self
            .client
            .post(url)
            .header("Accept", "application/json")
            .json(body)
            .send()
            .await
            .map_err(Self::map_err)?;
        let status = resp.status();
        if status.as_u16() == 404 {
            return Err(ProviderError::NotFound { status: 404 });
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ProviderError::Api {
                status: status.as_u16(),
                message: extract_api_message(&body),
            });
        }
        let text = resp.text().await.map_err(Self::map_err)?;
        serde_json::from_str(&text).map_err(|e| ProviderError::Parse(e.to_string()))
    }

    /// Comprueba que una URL multimedia responde con contenido reproducible.
    /// Para HLS descarga el manifiesto y valida `#EXTM3U`; para MP4 pide un rango mínimo.
    pub async fn probe_media(&self, url: &str, referer: Option<&str>, is_hls: bool) -> PResult<()> {
        let mut req = self.client.get(url);
        if let Some(r) = referer {
            req = req.header("Referer", r);
        }
        if is_hls {
            let resp = req.send().await.map_err(Self::map_err)?;
            let status = resp.status();
            if !status.is_success() {
                return Err(ProviderError::Api {
                    status: status.as_u16(),
                    message: "manifiesto HLS no disponible".into(),
                });
            }
            let text = resp.text().await.map_err(Self::map_err)?;
            if text.trim_start().starts_with("#EXTM3U") {
                Ok(())
            } else {
                Err(ProviderError::Parse("respuesta HLS inválida".into()))
            }
        } else {
            let resp = req
                .header("Range", "bytes=0-1023")
                .send()
                .await
                .map_err(Self::map_err)?;
            let status = resp.status();
            let ctype = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_ascii_lowercase();
            if (status.is_success() || status.as_u16() == 206) && !ctype.contains("text/html") {
                Ok(())
            } else {
                Err(ProviderError::Api {
                    status: status.as_u16(),
                    message: "archivo multimedia no disponible".into(),
                })
            }
        }
    }

    /// Descarga bytes (imágenes) con límite de tamaño.
    pub async fn fetch_bytes(
        &self,
        url: &str,
        referer: Option<&str>,
        max_bytes: usize,
    ) -> PResult<Vec<u8>> {
        let mut req = self.client.get(url).timeout(Duration::from_secs(40));
        if let Some(r) = referer {
            req = req.header("Referer", r);
        }
        let resp = req.send().await.map_err(Self::map_err)?;
        let status = resp.status();
        if !status.is_success() {
            return Err(ProviderError::Api {
                status: status.as_u16(),
                message: "no se pudo descargar la imagen".into(),
            });
        }
        if let Some(len) = resp.content_length() {
            if len as usize > max_bytes {
                return Err(ProviderError::Parse("imagen demasiado grande".into()));
            }
        }
        let bytes = resp.bytes().await.map_err(Self::map_err)?;
        if bytes.len() > max_bytes {
            return Err(ProviderError::Parse("imagen demasiado grande".into()));
        }
        Ok(bytes.to_vec())
    }
}

impl Default for HttpClient {
    fn default() -> Self {
        Self::new()
    }
}

fn extract_api_message(body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        for key in ["message", "error", "statusMessage"] {
            if let Some(s) = v.get(key).and_then(|x| x.as_str()) {
                if !s.is_empty() {
                    return s.chars().take(160).collect();
                }
            }
        }
    }
    "respuesta inesperada".into()
}
