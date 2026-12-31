//! Marca de la aplicación **Koma**: nombre, logotipo (marca «K» bermellón + wordmark)
//! e icono de ventana. Los PNG se generan a partir de `Koma.svg` y se embeben en el
//! ejecutable; el nombre interno del paquete y de la carpeta de datos sigue siendo
//! `animeplayer` por compatibilidad.

use egui::{Color32, ColorImage, Context, IconData, TextureHandle, TextureOptions};

/// Nombre visible de la aplicación.
pub const NAME: &str = "Koma";

/// Marca «K» (96×96 RGBA, fondo transparente) para la barra de navegación.
pub const MARK_96_PNG: &[u8] = include_bytes!("../../assets/brand/koma-mark-96.png");
/// Icono de ventana (256×256 RGBA, fondo transparente).
pub const ICON_256_PNG: &[u8] = include_bytes!("../../assets/icons/koma-256.png");

fn decode_rgba(png: &[u8]) -> (usize, usize, Vec<u8>) {
    let img = image::load_from_memory(png)
        .expect("recurso de marca Koma embebido")
        .to_rgba8();
    let (w, h) = img.dimensions();
    (w as usize, h as usize, img.into_raw())
}

/// Sube la marca a una textura de egui (una sola vez por contexto).
pub fn load_mark_texture(ctx: &Context) -> TextureHandle {
    let (w, h, rgba) = decode_rgba(MARK_96_PNG);
    let image = ColorImage::from_rgba_unmultiplied([w, h], &rgba);
    ctx.load_texture("koma_brand_mark", image, TextureOptions::LINEAR)
}

/// Icono de ventana (barra de título y barra de tareas) para `ViewportBuilder::with_icon`.
pub fn window_icon() -> IconData {
    let (w, h, rgba) = decode_rgba(ICON_256_PNG);
    IconData {
        rgba,
        width: w as u32,
        height: h as u32,
    }
}

/// Pinta la marca centrada verticalmente con su esquina superior izquierda en `top_left`,
/// ocupando `size` puntos de lado. Devuelve el rect ocupado.
pub fn paint_mark(
    painter: &egui::Painter,
    texture: &TextureHandle,
    top_left: egui::Pos2,
    size: f32,
) -> egui::Rect {
    let rect = egui::Rect::from_min_size(top_left, egui::Vec2::splat(size));
    painter.image(
        texture.id(),
        rect,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    rect
}
