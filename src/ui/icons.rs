//! Iconografía vectorial Lucide (TTF, licencia ISC incluida en assets/icons).
//! Un único trazo y peso; prohibido usar emojis como iconos.

use crate::ui::typography;
use egui::{Align2, Color32, Painter, Pos2, Rect};

pub const HOME: &str = "\u{E0F5}";
pub const COMPASS: &str = "\u{E09B}";
pub const BOOKMARK: &str = "\u{E060}";
pub const BOOKMARK_CHECK: &str = "\u{E51F}";
pub const BOOKMARK_PLUS: &str = "\u{E23D}";
pub const SETTINGS: &str = "\u{E154}";
pub const SEARCH: &str = "\u{E151}";
pub const X: &str = "\u{E1B2}";
pub const PLAY: &str = "\u{E13C}";
pub const PAUSE: &str = "\u{E12E}";
pub const SKIP_BACK: &str = "\u{E15F}";
pub const SKIP_FORWARD: &str = "\u{E160}";
pub const VOLUME_2: &str = "\u{E1AB}";
pub const VOLUME_1: &str = "\u{E1AA}";
pub const VOLUME_X: &str = "\u{E1AC}";
pub const CAPTIONS: &str = "\u{E3A4}";
pub const MAXIMIZE: &str = "\u{E112}";
pub const MINIMIZE: &str = "\u{E11A}";
pub const ARROW_LEFT: &str = "\u{E048}";
pub const CHEVRON_RIGHT: &str = "\u{E06F}";
pub const CHEVRON_DOWN: &str = "\u{E06D}";
pub const CHEVRON_UP: &str = "\u{E070}";
pub const CHECK: &str = "\u{E06C}";
pub const TRASH: &str = "\u{E18E}";
pub const ROTATE_CCW: &str = "\u{E148}";
pub const REFRESH_CW: &str = "\u{E145}";
pub const INFO: &str = "\u{E0F9}";
pub const STAR: &str = "\u{E176}";
pub const CIRCLE_ALERT: &str = "\u{E077}";
pub const WIFI_OFF: &str = "\u{E1AF}";
pub const HISTORY: &str = "\u{E1F5}";
pub const SLIDERS: &str = "\u{E29A}";
pub const AUDIO_LINES: &str = "\u{E55A}";
pub const MONITOR_PLAY: &str = "\u{E485}";
pub const CIRCLE: &str = "\u{E076}";
pub const CIRCLE_CHECK: &str = "\u{E226}";

/// El triángulo de PLAY apunta a la derecha: su masa visual queda a la izquierda de la caja
/// de tinta. Un pequeño desplazamiento hacia la derecha lo centra ópticamente en botones y
/// superposiciones circulares.
const PLAY_OPTICAL_SHIFT: f32 = 0.09;

/// Dibuja un icono centrado **ópticamente** en `center` con tamaño `size` (en puntos).
///
/// Los glifos Lucide no tienen su tinta simétrica respecto a la caja tipográfica (el
/// triángulo de reproducción, por ejemplo, está desplazado). En lugar de centrar la caja
/// lógica del texto, se mide el rectángulo real de la malla del glifo y se coloca su centro
/// de tinta sobre `center` (con un ajuste óptico extra para el triángulo de PLAY).
/// Devuelve el rectángulo que ocupa la tinta.
pub fn paint(painter: &Painter, glyph: &str, center: Pos2, size: f32, color: Color32) -> Rect {
    let font = typography::icons(size);
    let galley = painter.layout_no_wrap(glyph.to_owned(), font, color);
    let mut ink: Option<Rect> = None;
    for placed in &galley.rows {
        let b = placed
            .row
            .visuals
            .mesh_bounds
            .translate(placed.pos.to_vec2());
        ink = Some(match ink {
            Some(u) => u.union(b),
            None => b,
        });
    }
    if let Some(b) = ink {
        if b.is_positive() && b.width() <= size * 2.5 && b.height() <= size * 2.5 {
            let target = if glyph == PLAY {
                center + egui::vec2(size * PLAY_OPTICAL_SHIFT, 0.0)
            } else {
                center
            };
            let top_left = target - b.center().to_vec2();
            painter.galley(top_left, galley, color);
            return b.translate(top_left.to_vec2());
        }
    }
    // Respaldo (glifo ausente): centrado tipográfico clásico.
    painter.text(
        center,
        Align2::CENTER_CENTER,
        glyph,
        typography::icons(size),
        color,
    )
}

/// Dibuja un icono centrado ópticamente dentro de `rect`.
pub fn paint_in(painter: &Painter, glyph: &str, rect: Rect, size: f32, color: Color32) {
    paint(painter, glyph, rect.center(), size, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Todos los iconos usados quedan centrados ópticamente (su tinta) en el punto pedido,
    /// incluidas las distintas resoluciones/escalas.
    #[test]
    fn iconos_centrados_opticamente() {
        let ctx = egui::Context::default();
        crate::ui::typography::install(&ctx);
        let glyphs = [
            PLAY,
            PAUSE,
            SKIP_BACK,
            SKIP_FORWARD,
            STAR,
            VOLUME_2,
            VOLUME_1,
            VOLUME_X,
            CAPTIONS,
            SETTINGS,
            SEARCH,
            X,
            ARROW_LEFT,
            CHECK,
            HOME,
            COMPASS,
            BOOKMARK,
            CIRCLE,
            CIRCLE_CHECK,
            CIRCLE_ALERT,
            MAXIMIZE,
            MINIMIZE,
            REFRESH_CW,
            ROTATE_CCW,
            AUDIO_LINES,
            MONITOR_PLAY,
        ];
        for size in [14.0_f32, 18.0, 24.0] {
            let mut deltas: Vec<(&str, egui::Vec2, Rect)> = Vec::new();
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                for g in glyphs {
                    let target = egui::pos2(120.0, 80.0);
                    let ink = paint(ui.painter(), g, target, size, Color32::WHITE);
                    deltas.push((g, ink.center() - target, ink));
                }
            });
            // En un contexto sin backend las deltas de textura deben descartarse explícitamente.
            output.textures_delta.clear();
            for (g, delta, ink) in deltas {
                let expected = if g == PLAY {
                    egui::vec2(size * PLAY_OPTICAL_SHIFT, 0.0)
                } else {
                    egui::Vec2::ZERO
                };
                assert!(
                    (delta - expected).length() < 0.05,
                    "icono {g:?} (tamaño {size}) descentrado {delta:?} (tinta {ink:?})"
                );
                assert!(
                    ink.width() > 1.0 && ink.height() > 1.0,
                    "icono {g:?} sin tinta"
                );
            }
        }
    }
}
