//! Servicio de imágenes: descarga asíncrona con límite de concurrencia, caché en disco,
//! decodificación fuera del hilo principal, caché RAM LRU de texturas y aparición progresiva.

use crate::core::events::{AppEvent, EventBus};
use crate::providers::ProviderHub;
use crate::services::paths::AppPaths;
use egui::{Color32, ColorImage, CornerRadius, Rect, TextureHandle, TextureOptions, Ui};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

const FADE_SECS: f64 = 0.22;
const MAX_IMAGE_DIM: u32 = 1600;
const FAIL_RETRY_SECS: f64 = 20.0;

struct Entry {
    texture: TextureHandle,
    last_used: u64,
    bytes: usize,
    born: f64,
}

pub struct ImageManager {
    entries: HashMap<String, Entry>,
    pending: HashSet<String>,
    failed_at: HashMap<String, f64>,
    frame: u64,
    budget_bytes: usize,
    paths: AppPaths,
    rt: tokio::runtime::Handle,
    semaphore: Arc<Semaphore>,
}

impl ImageManager {
    pub fn new(
        paths: AppPaths,
        rt: tokio::runtime::Handle,
        cache_mb: usize,
        max_downloads: usize,
    ) -> Self {
        Self {
            entries: HashMap::new(),
            pending: HashSet::new(),
            failed_at: HashMap::new(),
            frame: 0,
            budget_bytes: cache_mb.max(8) * 1024 * 1024,
            paths,
            rt,
            semaphore: Arc::new(Semaphore::new(max_downloads.clamp(2, 12))),
        }
    }

    pub fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
    }

    pub fn set_budget_mb(&mut self, mb: usize) {
        self.budget_bytes = mb.clamp(8, 2048) * 1024 * 1024;
    }

    /// Cambia el límite de descargas simultáneas para las próximas peticiones.
    pub fn set_concurrency(&mut self, max_downloads: usize) {
        self.semaphore = Arc::new(Semaphore::new(max_downloads.clamp(2, 12)));
    }

    /// Número de texturas vivas (para diagnóstico).
    pub fn texture_count(&self) -> usize {
        self.entries.len()
    }

    /// Registra el resultado de una descarga/decodificación llegada desde Tokio.
    pub fn on_loaded(
        &mut self,
        ctx: &egui::Context,
        url: &str,
        result: Result<Arc<ColorImage>, String>,
    ) {
        self.pending.remove(url);
        match result {
            Ok(image) => {
                let [iw, ih] = image.resolution();
                let bytes = iw * ih * 4;
                let name = format!("img:{}", short_hash(url));
                let texture = ctx.load_texture(name, (*image).clone(), TextureOptions::LINEAR);
                let now = ctx.input(|i| i.time);
                self.entries.insert(
                    url.to_string(),
                    Entry {
                        texture,
                        last_used: self.frame,
                        bytes,
                        born: now,
                    },
                );
                self.failed_at.remove(url);
                ctx.request_repaint();
            }
            Err(e) => {
                tracing::debug!("imagen falló {url}: {e}");
                let now = ctx.input(|i| i.time);
                self.failed_at.insert(url.to_string(), now);
            }
        }
    }

    fn maybe_request(
        &mut self,
        providers: &ProviderHub,
        bus: &EventBus,
        url: &str,
        now: f64,
    ) -> bool {
        if url.is_empty() || self.entries.contains_key(url) || self.pending.contains(url) {
            return false;
        }
        if let Some(t) = self.failed_at.get(url) {
            if now - *t < FAIL_RETRY_SECS {
                return false;
            }
        }
        self.pending.insert(url.to_string());
        let providers = providers.clone();
        let paths = self.paths.clone();
        let bus = bus.clone();
        let sem = self.semaphore.clone();
        let url_owned = url.to_string();
        self.rt.spawn(async move {
            let res = load_image(providers, paths, &url_owned, sem).await;
            bus.send(AppEvent::Image {
                url: url_owned,
                result: res,
            });
        });
        true
    }

    /// Pinta una imagen ocupando exactamente `rect` con esquinas redondeadas.
    /// Si aún no está lista, pinta un marcador sutil del color de superficie.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        ui: &mut Ui,
        providers: &ProviderHub,
        bus: &EventBus,
        url: &str,
        rect: Rect,
        radius: u8,
        opacity: f32,
    ) -> egui::Response {
        let now = ui.input(|i| i.time);
        let resp = ui.interact(
            rect,
            ui.scope_id()
                .with(("img", url, rect.left() as i32, rect.top() as i32)),
            egui::Sense::hover(),
        );
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return resp;
        }
        self.maybe_request(providers, bus, url, now);
        let mut redraw = false;
        if let Some(entry) = self.entries.get_mut(url) {
            entry.last_used = self.frame;
            let age = (now - entry.born).max(0.0);
            let fade = if age >= FADE_SECS {
                1.0
            } else {
                redraw = true;
                ease_out_cubic((age / FADE_SECS) as f32)
            };
            let alpha = (opacity * fade).clamp(0.0, 1.0);
            let tint = Color32::from_white_alpha((alpha * 255.0).round() as u8);
            let img = egui::Image::new(egui::load::SizedTexture::new(
                entry.texture.id(),
                rect.size(),
            ))
            .corner_radius(CornerRadius::same(radius))
            .tint(tint);
            img.paint_at(ui, rect);
        } else {
            // Marcador de carga: superficie elevada, sin animaciones ni skeletons ruidosos.
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(radius),
                Color32::from_rgb(26, 26, 31).gamma_multiply(opacity),
            );
        }
        if redraw {
            ui.ctx().request_repaint();
        }
        resp
    }

    /// Libera texturas LRU cuando se supera el presupuesto de RAM configurado.
    pub fn end_frame(&mut self) {
        let total: usize = self.entries.values().map(|e| e.bytes).sum();
        if total <= self.budget_bytes {
            return;
        }
        let current = self.frame;
        let mut candidates: Vec<(u64, String, usize)> = self
            .entries
            .iter()
            .filter(|(_, e)| current.saturating_sub(e.last_used) > 2)
            .map(|(k, e)| (e.last_used, k.clone(), e.bytes))
            .collect();
        candidates.sort_by_key(|(last, _, _)| *last);
        let mut remaining = total;
        for (_, key, bytes) in candidates {
            if remaining <= self.budget_bytes {
                break;
            }
            if self.entries.remove(&key).is_some() {
                remaining = remaining.saturating_sub(bytes);
            }
        }
    }
}

fn short_hash(s: &str) -> String {
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    let out = h.finalize();
    let mut hex = String::with_capacity(16);
    for b in &out[..8] {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Descarga (o lee de disco) y decodifica una imagen. Se ejecuta en Tokio.
async fn load_image(
    providers: ProviderHub,
    paths: AppPaths,
    url: &str,
    semaphore: Arc<Semaphore>,
) -> Result<Arc<ColorImage>, String> {
    let key = short_hash(url);
    let path = paths.images_dir.join(format!("{key}.img"));
    let path_cl = path.clone();
    let mut bytes = tokio::task::spawn_blocking(move || std::fs::read(&path_cl).ok())
        .await
        .ok()
        .flatten();
    if bytes.is_none() {
        let _permit = semaphore.acquire().await.map_err(|e| e.to_string())?;
        // Otra tarea pudo descargarla mientras esperábamos el permiso.
        let path_cl = path.clone();
        bytes = tokio::task::spawn_blocking(move || std::fs::read(&path_cl).ok())
            .await
            .ok()
            .flatten();
        if bytes.is_none() {
            let fetched = providers
                .images
                .fetch_image(url)
                .await
                .map_err(|e| e.to_string())?;
            let p = path.clone();
            let data = fetched.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if let Some(parent) = p.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&p, &data);
            })
            .await;
            bytes = Some(fetched);
        }
    }
    let bytes = bytes.ok_or_else(|| "sin datos de imagen".to_string())?;
    let path_for_err = path.clone();
    let decoded = tokio::task::spawn_blocking(move || decode_image(&bytes))
        .await
        .map_err(|e| e.to_string())?;
    if decoded.is_err() {
        // Archivo corrupto en caché: se elimina para reintentar en la próxima petición.
        let _ = tokio::fs::remove_file(&path_for_err).await;
    }
    decoded.map(Arc::new)
}

/// Decodifica bytes de imagen a `ColorImage` reduciendo imágenes enormes (banners).
pub fn decode_image(bytes: &[u8]) -> Result<ColorImage, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let (w, h) = (img.width(), img.height());
    let img = if w > MAX_IMAGE_DIM {
        let new_h = ((h as f32) * (MAX_IMAGE_DIM as f32 / w as f32))
            .round()
            .max(1.0) as u32;
        img.resize_exact(MAX_IMAGE_DIM, new_h, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    if size[0] == 0 || size[1] == 0 {
        return Err("imagen vacía".into());
    }
    Ok(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

/// Caché de miniaturas en memoria para evitar releer/decodificar en cada frame (no usado
/// por texturas de egui, sí por pruebas y utilidades).
type TimedBytes = (Instant, Arc<Vec<u8>>);

#[derive(Default)]
pub struct ByteCache {
    map: Mutex<HashMap<String, TimedBytes>>,
}

impl ByteCache {
    pub fn insert(&self, k: String, v: Arc<Vec<u8>>) {
        self.map.lock().insert(k, (Instant::now(), v));
    }
    pub fn get_fresh(&self, k: &str, ttl: Duration) -> Option<Arc<Vec<u8>>> {
        let guard = self.map.lock();
        let (t, v) = guard.get(k)?;
        if t.elapsed() <= ttl {
            Some(v.clone())
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodifica_png_pequeno() {
        // PNG 1x1 rojo generado con la librería image.
        let mut buf = std::io::Cursor::new(Vec::new());
        let img = image::RgbaImage::from_pixel(2, 3, image::Rgba([232, 86, 63, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        let ci = decode_image(buf.get_ref()).unwrap();
        assert_eq!(ci.resolution(), [2, 3]);
        assert_eq!(
            ci.pixels()[0],
            egui::Color32::from_rgba_unmultiplied(232, 86, 63, 255)
        );
    }

    #[test]
    fn rechaza_bytes_invalidos() {
        assert!(decode_image(b"no es una imagen").is_err());
    }

    #[test]
    fn reduce_imagenes_grandes() {
        let img = image::RgbaImage::from_pixel(3200, 1000, image::Rgba([10, 20, 30, 255]));
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        let ci = decode_image(buf.get_ref()).unwrap();
        assert_eq!(ci.resolution(), [1600, 500]);
    }

    #[test]
    fn hash_estable() {
        assert_eq!(short_hash("abc").len(), 16);
        assert_eq!(short_hash("abc"), short_hash("abc"));
        assert_ne!(short_hash("abc"), short_hash("abd"));
    }
}
