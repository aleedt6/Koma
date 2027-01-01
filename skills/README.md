# Skills de diseño y referencias

Estas skills se descargaron el 2026-12-31 desde los repositorios indicados en el brief y se
instalaron localmente como **conocimiento de diseño e interacción**. Ninguna cambia el stack
(Rust + egui + eframe + glow + libmpv): sus principios se adaptaron a una aplicación nativa.
El 2027-01-01 se instalaron además las skills oficiales activas para el agente:
**Impeccable** en `.opencode/skills/impeccable/` (`npx impeccable install --providers=opencode
--project`) y **Code Simplification** en `.agents/skills/code-simplification/`
(`npx skills add addyosmani/agent-skills --skill code-simplification`, registrada en
`skills-lock.json`). La copia antigua duplicada de Impeccable en `skills/` se retiró.

| Carpeta local | Origen | Licencia | Qué se usa |
|---|---|---|---|
| `.opencode/skills/impeccable/` | https://github.com/pbakaus/impeccable (instalación oficial) | Apache 2.0 (`LICENSE`, `NOTICE.md`) | `SKILL.md`, `reference/` (craft-floor, critique, critique-rubric, audit, clarify, distill, polish, harden, layout, typeset, animate…) y `scripts/` |
| `.agents/skills/code-simplification/` | https://github.com/addyosmani/agent-skills (instalación oficial) | Ver el repositorio | Simplificación de código preservando comportamiento: KISS, DRY, YAGNI, Chesterton's Fence y verificación |
| `taste-skill/` | https://github.com/Leonxlnx/taste-skill (`skills/taste-skill`, `skills/taste-copywriting`; se omitieron assets/scripts pesados) | Ver `taste-skill/LICENSE` | Dirección de arte, jerarquía, composición, escritura de UI, listas de anti-slop |
| `emilkowalski-skills/` | https://github.com/emilkowalski/skills | Ver `emilkowalski-skills/LICENSE` | `apple-design`, `emil-design-eng`, `improve-animations`: frecuencia, duración, easing, interrumpibilidad, reduced motion |
| `interface-design/` | https://github.com/Dammyjay93/interface-design | Ver `LICENSE` | Intención, jerarquía, capas sutiles, densidad, color con origen |
| `ui-ux-pro-max-skill/` | https://github.com/nextlevelbuilder/ui-ux-pro-max-skill (`design`, `design-system`, `ui-ux-pro-max`) | Ver `LICENSE` | Tokens, especificaciones de componentes, estados |
| `anthropic-skills/frontend-design/` | https://github.com/anthropics/skills (`skills/frontend-design`) | Ver `THIRD_PARTY_NOTICES.md` | Originalidad, tipografía, crítica, escritura |
| `design-motion-principles/` | https://github.com/kylezantos/design-motion-principles | Ver `LICENSE` | Frecuencia de animación, accesibilidad, anti-checklist |
| `ui-skills/` | https://github.com/ibelick/ui-skills | Ver `LICENSE` | Interacción, rendimiento, vocabulario de animación |

## Cómo se adaptaron a egui

- **Sin CSS/React**: duraciones, curvas y principios se implementaron en
  `src/ui/animations.rs` (tweens basados en tiempo, interrumpibles, `reduced_motion`).
- **Movimiento**: hover 120 ms, press 80 ms, menús 160-200 ms, cambio de pantalla 200 ms,
  controles 140 ms, zoom de portada 1.03, fade de imágenes 220 ms. Entradas con ease-out
  fuerte `cubic-bezier(0.23, 1, 0.32, 1)`; movimiento con `cubic-bezier(0.77, 0, 0.175, 1)`.
  Nada de ease-in. Las acciones disparadas por teclado no se animan.
- **Craft floor**: contraste suficiente (texto principal ≥ 4.5:1 sobre superficies), un solo
  foco por pantalla, jerarquía por peso/color/tamaño, superficies en capas apenas perceptibles
  (`bg → surface_1 → surface_2 → surface_3`), bordes con opacidad baja, inputs más oscuros que
  su entorno, sin bordes en cada elemento ni tarjetas anidadas.
- **Anti AI-slop**: sin gradientes morados/azules, sin neón, sin emojis, sin "eyebrows" en
  mayúsculas ni numeración decorativa, sin badges inventados, sin carruseles automáticos, sin
  métricas decorativas. Degradados solo como protección de lectura sobre imágenes reales.
- **Escritura**: verbos directos y consistentes ("Reproducir", "Continuar", "Guardar"),
  errores que explican problema y recuperación, estados vacíos que orientan.
- **Auditoría**: cada pantalla se revisó con capturas reales de la aplicación en ejecución.

## Referencias de producto consultadas

- Seanime (https://github.com/5rahim/seanime) — flujo catálogo → ficha → episodios → reproductor.
- IINA (https://github.com/iina/iina) — reproductor minimalista, controles que se ocultan.
- mpv (https://github.com/mpv-player/mpv, https://github.com/mpv-player/mpv-examples) — Render API (`render.h`, `render_gl.h`).
- egui (https://github.com/emilk/egui) — widgets, `Painter`, `PaintCallback`, `egui_glow`.
- Zed (https://github.com/zed-industries/zed) — precisión visual de escritorio.
- gpui-kit (https://github.com/longbridge/gpui-kit) — composición de componentes nativos.
- Lucide (https://github.com/lucide-icons/lucide) — iconografía vectorial (TTF + licencia ISC incluida).
- Fluent 2 (https://fluent2.microsoft.design/), easing.dev (https://easing.dev/) — curvas y pautas de escritorio.
