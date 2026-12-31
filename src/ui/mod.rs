//! Interfaz gráfica nativa (egui). Sin HTML, CSS ni JavaScript.

pub mod animations;
pub mod brand;
pub mod components;
pub mod icons;
pub mod paint;
pub mod screens;
pub mod theme;
pub mod typography;

pub use theme as t;

/// Instala tipografía, iconos y tema visual en el contexto de egui.
pub fn install(ctx: &egui::Context) {
    typography::install(ctx);
    theme::install(ctx);
}

/// Publica el estado de movimiento reducido en la memoria de egui para que los
/// componentes reutilizables (botones, sliders) lo consulten sin acoplamiento.
pub fn set_reduced_motion(ctx: &egui::Context, reduced: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("reduced_motion"), reduced));
}
