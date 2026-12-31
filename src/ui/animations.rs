//! Sistema de animaciones nativo, basado en tiempo, interrumpible y con opción de
//! movimiento reducido. Curvas tomadas de easing.dev / Emil Kowalski (ver AGENTS.md).

use egui::{Id, Ui};

// Duraciones (segundos)
pub const D_HOVER: f32 = 0.12;
pub const D_PRESS: f32 = 0.08;
pub const D_MENU: f32 = 0.16;
pub const D_SCREEN: f32 = 0.20;
pub const D_CONTROLS: f32 = 0.14;
pub const D_IMAGE: f32 = 0.22;
pub const D_INDICATOR: f32 = 0.20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    Linear,
    /// cubic-bezier(0.23, 1, 0.32, 1) — entradas / hover (ease-out fuerte).
    EaseOut,
    /// cubic-bezier(0.77, 0, 0.175, 1) — movimiento en pantalla.
    EaseInOut,
    /// cubic-bezier(0.25, 0.1, 0.25, 1) — cambios de color.
    Standard,
}

impl Easing {
    pub fn apply(self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Easing::Linear => x,
            Easing::EaseOut => cubic_bezier(0.23, 1.0, 0.32, 1.0, x),
            Easing::EaseInOut => cubic_bezier(0.77, 0.0, 0.175, 1.0, x),
            Easing::Standard => cubic_bezier(0.25, 0.1, 0.25, 1.0, x),
        }
    }
}

/// Resuelve una curva cubic-bezier(x1,y1,x2,y2) para un progreso x ∈ [0,1].
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;
    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;
    let sample_x = |t: f32| ((ax * t + bx) * t + cx) * t;
    let sample_dx = |t: f32| (3.0 * ax * t + 2.0 * bx) * t + cx;
    // Newton-Raphson con respaldo de bisección (robusto para todas las curvas).
    let mut t = x;
    for _ in 0..8 {
        let x_err = sample_x(t) - x;
        if x_err.abs() < 1e-5 {
            break;
        }
        let d = sample_dx(t);
        if d.abs() < 1e-5 {
            break;
        }
        t = (t - x_err / d).clamp(0.0, 1.0);
    }
    if (sample_x(t) - x).abs() > 1e-3 {
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        t = x;
        for _ in 0..16 {
            let cur = sample_x(t);
            if (cur - x).abs() < 1e-5 {
                break;
            }
            if cur < x {
                lo = t;
            } else {
                hi = t;
            }
            t = (lo + hi) * 0.5;
        }
    }
    ((ay * t + by) * t + cy) * t
}

/// Tween escalar basado en tiempo. `animate_to` reapunta desde el valor actual
/// (interrumpible) y nunca mueve la geometría del layout.
#[derive(Debug, Clone, Copy)]
pub struct Anim {
    pub value: f32,
    from: f32,
    to: f32,
    start: f64,
    duration: f32,
    easing: Easing,
    pub active: bool,
}

impl Anim {
    pub const fn new(value: f32) -> Self {
        Self {
            value,
            from: value,
            to: value,
            start: 0.0,
            duration: 0.0,
            easing: Easing::EaseOut,
            active: false,
        }
    }

    /// Valor en el instante `now` sin mutar el estado.
    pub fn value_at(&self, now: f64) -> f32 {
        if !self.active {
            return self.value;
        }
        let t = if self.duration <= 0.0 {
            1.0
        } else {
            ((now - self.start) / self.duration as f64) as f32
        };
        if t >= 1.0 {
            self.to
        } else if t <= 0.0 {
            self.from
        } else {
            self.from + (self.to - self.from) * self.easing.apply(t)
        }
    }

    /// Avanza la animación y devuelve el valor actualizado.
    pub fn update(&mut self, now: f64) -> f32 {
        if !self.active {
            return self.value;
        }
        let t = if self.duration <= 0.0 {
            1.0
        } else {
            ((now - self.start) / self.duration as f64) as f32
        };
        if t >= 1.0 {
            self.value = self.to;
            self.active = false;
        } else {
            self.value = if t <= 0.0 {
                self.from
            } else {
                self.from + (self.to - self.from) * self.easing.apply(t)
            };
        }
        self.value
    }

    /// Inicia (o reapunta) la animación hacia `target`.
    pub fn animate_to(
        &mut self,
        target: f32,
        now: f64,
        duration: f32,
        easing: Easing,
        reduced_motion: bool,
    ) {
        let current = self.value_at(now);
        self.value = current;
        if reduced_motion || duration <= 0.0 || (current - target).abs() < 0.0001 {
            self.value = target;
            self.to = target;
            self.from = target;
            self.active = false;
            return;
        }
        // Si ya vamos hacia el mismo objetivo y sigue activa, no se reinicia.
        if self.active && (self.to - target).abs() < 0.0001 {
            return;
        }
        self.from = current;
        self.to = target;
        self.start = now;
        self.duration = duration;
        self.easing = easing;
        self.active = true;
    }

    pub fn is_animating(&self) -> bool {
        self.active
    }
}

/// Estado de hover animado por widget (guardado en la memoria temporal de egui).
/// Devuelve un factor 0..1 con ease-out de 120 ms; solicita repaint solo mientras anima.
pub fn hover_factor(ui: &Ui, id: Id, hovered: bool, reduced_motion: bool) -> f32 {
    let now = ui.input(|i| i.time);
    let target = if hovered { 1.0 } else { 0.0 };
    let existing = ui.ctx().data(|d| d.get_temp::<Anim>(id));
    let mut anim = match existing {
        Some(a) => a,
        None => Anim::new(target),
    };
    anim.animate_to(target, now, D_HOVER, Easing::EaseOut, reduced_motion);
    let v = anim.update(now);
    if anim.active {
        ui.ctx().request_repaint();
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, anim));
    v
}

/// Transición de aparición de pantalla (0 → 1) para el contenido.
pub fn screen_appear(ui: &Ui, key: Id, reduced_motion: bool) -> f32 {
    let now = ui.input(|i| i.time);
    let mut anim = ui
        .ctx()
        .data(|d| d.get_temp::<Anim>(key))
        .unwrap_or_else(|| {
            let mut a = Anim::new(0.0);
            a.animate_to(1.0, now, D_SCREEN, Easing::EaseOut, reduced_motion);
            a
        });
    let v = anim.update(now);
    if anim.active {
        ui.ctx().request_repaint();
    }
    ui.ctx().data_mut(|d| d.insert_temp(key, anim));
    v
}

/// Reinicia una transición de aparición (al cambiar de pantalla).
pub fn restart_appear(ctx: &egui::Context, key: Id, reduced_motion: bool) {
    let now = ctx.input(|i| i.time);
    let mut a = Anim::new(0.0);
    a.animate_to(1.0, now, D_SCREEN, Easing::EaseOut, reduced_motion);
    ctx.data_mut(|d| d.insert_temp(key, a));
}

/// Interpola un color con un factor 0..1.
pub fn lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    crate::ui::theme::mix(a, b, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curvas_en_los_extremos() {
        for e in [
            Easing::Linear,
            Easing::EaseOut,
            Easing::EaseInOut,
            Easing::Standard,
        ] {
            assert!((e.apply(0.0) - 0.0).abs() < 1e-4);
            assert!((e.apply(1.0) - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn ease_out_es_rapido_al_inicio() {
        // Con ease-out fuerte, a mitad de tiempo ya se recorrió > 70 % del trayecto.
        assert!(Easing::EaseOut.apply(0.5) > 0.7);
        // Ease-in-out (0.77, 0, 0.175, 1): arranque lento, aceleración central y frenada suave.
        assert!(Easing::EaseInOut.apply(0.25) < 0.15);
        assert!(Easing::EaseInOut.apply(0.75) > 0.85);
        assert!(Easing::EaseInOut.apply(0.5) > 0.45 && Easing::EaseInOut.apply(0.5) < 0.75);
    }

    #[test]
    fn anim_es_interrumpible_y_conserva_valor() {
        let mut a = Anim::new(0.0);
        a.animate_to(1.0, 0.0, 1.0, Easing::Linear, false);
        assert!((a.update(0.5) - 0.5).abs() < 1e-3);
        // Se interrumpe a mitad y vuelve a 0 desde 0.5 (sin saltos) en 1 s.
        a.animate_to(0.0, 0.5, 1.0, Easing::Linear, false);
        assert!((a.update(0.5) - 0.5).abs() < 1e-3);
        assert!((a.update(0.75) - 0.375).abs() < 1e-3);
        assert!((a.update(1.0) - 0.25).abs() < 1e-3);
        assert!((a.update(1.5) - 0.0).abs() < 1e-3);
        assert!(!a.active);
    }

    #[test]
    fn anim_se_detiene_al_terminar() {
        let mut a = Anim::new(0.0);
        a.animate_to(1.0, 10.0, 0.2, Easing::EaseOut, false);
        assert!(a.active);
        let _ = a.update(10.3);
        assert!(!a.active);
        assert_eq!(a.value, 1.0);
    }

    #[test]
    fn movimiento_reducido_es_instantaneo() {
        let mut a = Anim::new(0.0);
        a.animate_to(1.0, 5.0, 0.2, Easing::EaseOut, true);
        assert!(!a.active);
        assert_eq!(a.value, 1.0);
    }
}
