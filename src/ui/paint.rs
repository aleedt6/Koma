//! Utilidades de pintado de bajo nivel: degradados (solo para proteger texto sobre
//! imágenes o barras del reproductor) y spinner.

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};

/// Degradado lineal con paradas `(t, color)` (t de 0 a 1).
/// `horizontal = true` va de izquierda a derecha; si no, de arriba abajo.
pub fn gradient_rect(painter: &Painter, rect: Rect, horizontal: bool, stops: &[(f32, Color32)]) {
    if stops.is_empty() || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mut mesh = Mesh::default();
    let mut stops_sorted: Vec<(f32, Color32)> = stops.to_vec();
    stops_sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let n = stops_sorted.len();
    for (i, (t, color)) in stops_sorted.iter().enumerate() {
        let t = t.clamp(0.0, 1.0);
        let (a, b) = if horizontal {
            let x = rect.left() + rect.width() * t;
            (Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom()))
        } else {
            let y = rect.top() + rect.height() * t;
            (Pos2::new(rect.left(), y), Pos2::new(rect.right(), y))
        };
        mesh.vertices.push(Vertex {
            pos: a,
            uv: WHITE_UV,
            color: *color,
        });
        mesh.vertices.push(Vertex {
            pos: b,
            uv: WHITE_UV,
            color: *color,
        });
        if i > 0 {
            let base = (i as u32 - 1) * 2;
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base + 1, base + 3, base + 2);
        }
    }
    let _ = n;
    painter.add(Shape::mesh(mesh));
}

/// Spinner vectorial simple (arco giratorio). El llamador debe solicitar repaint mientras
/// esté visible.
pub fn spinner(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    time: f64,
    color: Color32,
    width: f32,
) {
    let rotation = (time * 1.15) as f32 * std::f32::consts::TAU;
    let segments = 28;
    let sweep = std::f32::consts::TAU * 0.78;
    let mut points = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let f = i as f32 / segments as f32;
        let a = rotation + sweep * f;
        points.push(Pos2::new(
            center.x + radius * a.cos(),
            center.y + radius * a.sin(),
        ));
    }
    painter.add(Shape::line(points, Stroke::new(width, color)));
    // Punto de cabeza para dar sensación de dirección.
    let a = rotation + sweep;
    painter.circle_filled(
        Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin()),
        width * 0.9,
        color,
    );
}
