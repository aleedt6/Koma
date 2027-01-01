# Koma - restricciones permanentes del proyecto

Este archivo define las reglas arquitectónicas, visuales y de producto que toda persona
(o agente) que modifique el proyecto debe respetar. Si algo aquí contradice una petición
puntual, gana la petición puntual, pero por defecto estas reglas son vinculantes.

La aplicación se llama **Koma** en todos los ámbitos: paquete y librería Rust (`koma`),
binario `koma.exe`, distribución e instalador (`Koma.exe`, `Koma-Setup-<versión>.exe`), título
de ventana, marca e icono, carpeta de datos `%APPDATA%\Koma`, caché `%LOCALAPPDATA%\Koma\cache`,
base de datos `koma.db`, registro `koma.log`, variables de entorno `KOMA_*` y repositorio
`github.com/aleedt6/Koma`. Los nombres históricos `AnimePlayer`, `animeplayer.db`,
`%APPDATA%\AnimePlayer` y `ANIMEPLAYER_*` solo se aceptan como alias de migración
(`src/services/paths.rs`, `main.rs`, `mpv.rs`, `autopilot.rs`); no deben aparecer en textos
visibles ni en código nuevo.

## 1. Producto

Aplicación nativa de escritorio para Windows x64 que permite: abrir la app, ver un catálogo
real de anime, buscar, consultar la ficha, elegir episodio, reproducirlo dentro de la misma
ventana y continuar desde donde se dejó. Todo en español.

Áreas principales (solo cuatro): **Inicio**, **Explorar**, **Mi lista** y **Reproductor**.
La ficha del anime es una vista integrada dentro del flujo de catálogo. La configuración vive
en un icono discreto. No hay perfiles, cuentas, redes sociales, logros ni secciones decorativas.

## 2. Stack obligatorio y prohibiciones

- Rust estable, `egui` + `eframe` (backend `glow`, OpenGL), `libmpv` vía Render API,
  Tokio, Reqwest, Serde/serde_json, SQLite (rusqlite bundled), `image`, `tracing`.
- **Prohibido**: Tauri, Electron, WebView2, Chromium, CEF, Wry, React/Vue/Svelte, HTML/CSS/JS
  como interfaz, Node.js en ejecución, navegadores embebidos o headless, servidores localhost
  para la UI, reproductores externos y ventanas externas de mpv. La UI se dibuja con egui y
  `egui::Painter`; el vídeo se pinta en la misma ventana con OpenGL.
- HTTP/JSON contra APIs externas sí está permitido y es la única fuente de datos.
- Un único ejecutable principal (`Koma.exe`, binario Cargo `koma`) + `libmpv-2.dll` (y recursos embebidos).
- No abrir navegadores externos bajo ninguna circunstancia.

## 3. Datos y proveedores (verificado 2026-12-31)

API no oficial de AnimeAV1 — base `https://animeav1.ahmedrangel.com/api`:

| Uso | Petición | Notas verificadas |
|---|---|---|
| Búsqueda / catálogo / filtros | `GET /search/by-url?url=<url animeav1.com/catalogo codificada>` | Devuelve `data.{currentPage,hasNextPage,previousPage,nextPage,totalPages,totalResults,media[]}`; `media[] = {id,title,cover,synopsis,slug,type,url}`. Parámetros del catálogo: `page, order, letter, status, genre, category, minYear, maxYear, search`. `order`: `default, score, popular, title, latest_added, latest_released`. `category`: `tv-anime, pelicula, especial, ova, ona`. `status`: `emision, finalizado, proximamente`. El catálogo sin filtros está limitado a 1000 resultados / 50 páginas. |
| Búsqueda simple (respaldo) | `GET /search?query=<texto>&page=<n>` | Misma forma de respuesta. |
| Filtros (respaldo, marcado deprecado por el autor) | `POST /search/by-filter?order=<orden>&page=<n>` con `{types,genres,statuses}` | Sin filtro de año. |
| Ficha | `GET /anime/{slug}` | `data`: `id,title,slug,alternative_titles,status,rating,type,cover,synopsis,genres,year,start_date,end_date,malId,mature,votes,episodes[{number,slug,thumbnail,url}],url,related[{title,relation,slug,cover,year,start_date,url}]`. |
| Fuentes del episodio | `GET /anime/{slug}/{episode}` | `data.{title,number,embeds[{name,url,type}],downloads[]}`; `type` = `SUB` o `DUB`. |
| Últimos episodios | `GET /list/latest-episodes` | `data[] = {title,number,cover,slug,url}`; el slug del episodio termina en `-<número>` y `url` es `https://animeav1.com/media/<slug-anime>/<episodio>`. |

Tiempos de salto — **AniSkip v2** (`https://api.aniskip.com`, verificado 2026-12-31):
`GET /v2/skip-times/{animeId}/{episode}?types[]=op&types[]=ed&types[]=mixed-op&types[]=mixed-ed&types[]=recap&episodeLength=<s>`
(`animeId` = MAL id; 404 = sin datos). `GET /v2/relation-rules/{animeId}` redirige numeración de
episodios entre temporadas (`from.start..end` → `to.malId`, `to.start..end`). Los intervalos se
validan contra la duración real (se descartan no finitos, invertidos, < 2 s, fuera del episodio
o con final > duración + 5 s; los finales ligeramente posteriores se recortan). Se cachean en
SQLite (`skip_times` 7 días, `skip_rules` 30 días). La consulta es asíncrona tras cargar el
vídeo, nunca bloquea el arranque, se cancela al cambiar de episodio y su ausencia/fallo no
muestra errores. Nunca se inventan tiempos.

Metadatos complementarios: **AniList GraphQL** (`POST https://graphql.anilist.co`),
`Media(idMal: $idMal, type: ANIME)` → `bannerImage`, `coverImage.extraLarge`, títulos
romaji/english/native, `genres`, `averageScore`, `seasonYear`, `status`, `episodes`,
`duration`, `studios`, `relations`. Se asocia por `malId` (identificador estable) y se valida
con título normalizado/títulos alternativos, año, formato y número de episodios. Si la
coincidencia es ambigua o no supera la validación, se conservan solo los datos de AnimeAV1.
Nunca se inventan campos ausentes ni se mezclan temporadas, películas, especiales o remakes.

Resolución de streams (verificada):

- `HLS` (Zilla): `GET https://player.zilla-networks.com/play/{id}` → m3u8 directo en
  `https://player.zilla-networks.com/m3u8/{id}` (HLS VOD coninit/segmentos `.html` MPEG-TS).
  Enviar `Referer: https://player.zilla-networks.com/` y `Origin`/UA de navegador.
- `MP4Upload`: la página `/embed-<id>.html` contiene `<video src="https://...mp4">`.
- `YourUpload`: la página `/embed/<id>` contiene `file: 'https://...mp4'` (puede redirigir).
- Otros embeds (Voe, Byse, StreamTape, UPNShare) dependen de JavaScript/Cloudflare/anti-bot:
  se descartan como fuentes si no se puede resolver un archivo multimedia directo sin navegador.
  No se elude DRM ni controles de acceso. Nunca se pasa una página HTML/iframe a libmpv.
- Selección automática en segundo plano: preferencia de audio (SUB por defecto, DUB opcional),
  comprobación de disponibilidad, reintentos limitados, cambio de servidor ante error,
  renovación de enlaces temporales (las URLs de embed caducan → volver a pedir embeds) y
  conservación de la posición al cambiar de servidor. La UI solo muestra el selector de servidor
  cuando es necesario.

### Agregador multiproveedor (v1.2.0)

- **AnimeAV1** sigue siendo el proveedor nativo principal; el resto se integra sin pestañas,
  insignias ni selección manual obligatoria, mediante un único catálogo y una única ficha.
- **Cliente Stremio nativo** (`src/providers/stremio.rs`): consume por HTTP/JSON el addon
  público AnimES (`manifest.json`, `catalog`, `meta`, `stream`) con `reqwest`/`serde`; nunca
  instala Stremio ni ejecuta Node/JavaScript de terceros. Proveedores verificados con
  catálogo, ficha y streams: `tioanime`, `henaojara`, `latanime`, `porygonsubs` (claves de
  slug `proveedor:id`, p. ej. `tioanime:sousou-no-frieren`).
- Solo se aceptan streams con URL multimedia directa (`mp4`, `m3u8`, `webm`, `mkv`, `mov`),
  respetando `Referer`/`User-Agent` de `behaviorHints.proxyHeaders`. Se descartan torrents,
  YouTube y páginas HTML/iframe; nunca se pasa HTML a libmpv.
- **Identidad**: `anime_id` canónico estable por título normalizado + año + formato para
  fichas externas; IDs sintéticos en rango alto; `provider_entries` asocia proveedores a la
  ficha y `anime_id_map` guarda las correspondencias Fribb (`anime-list-full.json`, TTL 7 días,
  descarga en segundo plano). AniList se valida también por título cuando la ficha externa no
  trae `malId` (`metadata_by_title`).
- **Fusión**: catálogos concurrentes deduplicados por título normalizado (quitando sufijos de
  idioma); nunca se fusionan temporadas distintas, películas, OVAs, especiales ni remakes
  (marcadores de temporada, año, formato y número de episodios deben cuadrar). Se fusionan
  episodios faltantes de otros proveedores. Las fuentes de un episodio se piden en paralelo
  al proveedor base y a los asociados, deduplicando por URL.
- **Selección**: preferencias de idioma (`Automático`, `Subtitulado`, `Español latino`,
  `Español castellano`, `Idioma original`), `Usar otro idioma si falta`, `Calidad preferida`
  (`Automática`/`480p`/`720p`/`1080p`/`1440p`/`2160p`), servidor preferido
  (`Automático — Mejor disponible`). Puntuación dinámica 0-100 con estadísticas locales
  (`server_stats`: intentos, éxitos, errores, interrupciones, tiempo hasta primer fotograma,
  buffering, resoluciones, última reproducción/error); las fuentes nuevas parten neutras.
  Fallback automático con aviso «Cambiando de servidor…», sin bucles infinitos.
- **Registros**: nunca escribir tokens, cookies ni URLs firmadas completas en `koma.log`
  (solo esquema y host). Los diagnósticos van al registro, no a la interfaz.
- **Persistencia**: migración aditiva v3 (`server_stats`, `anime_id_map`, `provider_entries`).
  Antes de migrar una base existente se guarda una copia `koma.db.bak-v<versión>` junto a ella;
  nunca se borran historial, progreso ni favoritos.
- **Pendientes conocidos**: JKAnime, MonosChinos y AnimeJL no están integrados (el addon no los
  sirve por bloqueos/anti-bot y sus scrapers dependen de JavaScript/Cloudflare); Apotoxin
  Fansub solo se anuncia en streams del addon para Detective Conan y no se verificó como
  fuente independiente. No afirmar que funcionan sin comprobarlo.

## 4. Reproducción (libmpv)

- Se usa la Render API de libmpv (`render.h` / `render_gl.h`): `mpv_render_context_create`,
  `mpv_render_context_render`, `mpv_render_context_set_update_callback`,
  `MPV_RENDER_PARAM_OPENGL_FBO`. El vídeo se renderiza en un FBO propio (textura GPU) y se
  compone con un shader en un `egui::PaintCallback`; no se transfieren fotogramas por CPU.
- `unsafe`/FFI encapsulado en `src/player/mpv.rs` y `src/player/renderer.rs`. Invariantes:
  el `mpv_handle` y el `mpv_render_context` se destruyen en el orden correcto; los callbacks
  (`update_callback`, `wakeup`) solo usan el `egui::Context` mientras el puntero siga vivo;
  todo el estado GL se guarda y restaura alrededor del render de mpv; el FBO/textura se
  recrea solo cuando cambia el tamaño y se libera al cerrar el reproductor.
- El contexto OpenGL vive en el hilo de la UI (eframe/glow). La decodificación de mpv ocurre
  en sus propios hilos. La UI sondea/observa propiedades de mpv y no bloquea.
- Sin controles de mpv (OSD/controles desactivados). Todos los controles son propios.
- Controles: barra superior (volver, título, temporada/episodio) y barra inferior (progreso,
  tiempo actual/total, play/pausa, episodio anterior/siguiente, volumen, subtítulos,
  configuración, pantalla completa). Menú de configuración: velocidad, pista de audio, pista
  de subtítulos, servidor cuando sea necesario y calidad solo si existen variantes reales.
- Los controles se ocultan suavemente tras ~2,5 s de inactividad y reaparecen al instante con
  cualquier interacción; no se ocultan mientras el puntero está sobre ellos o hay un menú abierto.
- Atajos (ignorados si hay un campo de texto enfocado): Espacio, F, Escape, M, ←/→ ±5 s,
  ↑/↓ volumen, N siguiente, P anterior, C subtítulos, S saltar contenido AniSkip. Doble clic =
  pantalla completa. Clic simple = play/pausa.
- AniSkip: modos por tipo (opening/ending/recapitulación): Manual (botón flotante), Automático
  (salta al entrar en el intervalo) y Desactivado. Botón flotante abajo a la derecha, visible
  aunque los controles estén ocultos, con animación de entrada/salida; se coloca encima de la
  tarjeta de siguiente episodio si coinciden. Saltar mantiene el estado pausa/reproducción.
  Evitar saltos duplicados; si el usuario retrocede manualmente tras un salto automático, ese
  intervalo no se vuelve a saltar solo en el episodio; el estado se reinicia al cambiar de
  episodio. El botón nunca aparece si no hay tiempos reales.
- Transición de siguiente episodio: en los últimos 15 s, con autoplay activo y siguiente
  episodio disponible, tarjeta compacta abajo a la derecha ("Siguiente episodio", número,
  cuenta atrás, "Reproducir ahora", cancelar). La cuenta atrás se detiene con la pausa; se
  oculta al retroceder fuera del tramo; cancelar se respeta durante el episodio actual. Se
  precargan solo los embeds (metadatos) del siguiente episodio, nunca el vídeo. Al terminar de
  verdad (MPV_EVENT_END_FILE motivo EOF, validando que la posición no sea muy anterior a la
  duración), se guarda progreso/visto, se identifica el siguiente episodio del mismo anime y se
  reproduce en la misma ventana conservando pantalla completa, volumen, silencio, velocidad,
  pista de audio, subtítulos y servidor preferido. Un EOF prematuro se trata como fallo de
  servidor (fallback). Eventos STOP/errores/cambios manuales no cuentan como fin. Si no hay
  siguiente episodio no se inicia otro anime: se ofrece volver a la ficha.
- Rueda del ratón sobre toda el área de reproducción: ±5 % por paso (0–100 %), muescas `Line`
  = un paso exacto por muesca, `Point` de alta precisión acumuladas (40 pt por paso). No se
  captura con menús/paneles abiertos. Subir volumen estando en silencio restaura el audio.
  El volumen se sincroniza entre rueda, slider, teclado, botón de silencio, mpv y SQLite.
- OSD de volumen (único): icono según nivel/silencio, barra horizontal en color de acento con
  transición suave, porcentaje alineado a la derecha; aparece suave, se reinicia con cada
  cambio y desaparece ~1 s después. Modificar el volumen no muestra los controles.
- Indicadores temporales de salto ±5 s, subtítulos y saltos AniSkip. Reanudación automática.
  Autoplay configurable. Subtítulos ASS/SSA/SRT y múltiples pistas de audio vía mpv.

## 5. Persistencia (SQLite)

Progreso manual (sin reproducir): en la ficha, el botón circular derecho de cada episodio lo
marca/desmarca como visto (`set_episodes_watched`) y «Marcar temporada como vista» /
«Desmarcar temporada» aplica a todos los episodios de la temporada abierta; `completed` y
`last_episode` se recalculan siempre (el anime pasa solo entre «En progreso» y «Finalizados»).
En Mi lista, la papelera al pasar el cursor quita el anime de «En progreso» o «Finalizados»
borrando su progreso (`remove_anime_progress`: `episode_progress` + `anime_state`); los
favoritos nunca se tocan.

Directorio de datos estándar de Windows (`%APPDATA%\Koma`), caché en
`%LOCALAPPDATA%\Koma\cache` (migración automática desde `AnimePlayer` en el primer arranque).
Tablas: `settings`, `favorites`, `anime_state`,
`episode_progress`, `metadata_cache`, `catalog_cache`, `provider_links`, `skip_times`,
`skip_rules`, `migrations` (`PRAGMA user_version`, migraciones aditivas v1 y v2).
Identificadores estables (`anime_id` de AnimeAV1 + `mal_id`).
Guardar progreso periódicamente y al pausar, cambiar de episodio, volver o cerrar.
Actualizar el catálogo nunca borra progreso personal. Migraciones versionadas y aditivas.

## 6. Dirección visual (vinculante)

Identidad: **grafito cálido + acento bermellón japonés (shu-iro)**, cinematográfica, sobria.

- Marca **Koma** (`src/ui/brand.rs`): marca «K» bermellón `#FA5B48` (PNG rasterizados de
  `Koma.svg` en `assets/brand/koma-mark-{96,512}.png`) + wordmark «Koma» en Manrope ExtraBold
  en la navegación; icono de ventana `assets/icons/koma-256.png` e icono del ejecutable
  `assets/icons/koma.ico` (incrustado con `winresource` en `build.rs`). El nombre visible es
  siempre «Koma».
- Modales y popovers: el fondo atenuado y el modal van en `Order::Foreground` (el modal creado
  después); **no** usar `Order::Tooltip` para modales, porque los popups de los desplegables
  (`ComboBox`) se dibujan en `Foreground` y quedarían ocultos detrás. El cuerpo con scroll de
  un modal reserva una franja propia a la derecha para que la barra flotante no se superponga
  a textos ni controles; cabecera y pie (con la acción principal) permanecen fijos.
- Tokens (en `src/ui/theme.rs`; no usar colores hardcodeados fuera de ahí):
  - `bg = #0C0C0E`, `surface_1 = #131316`, `surface_2 = #1A1A1F`, `surface_3 = #24242A`
  - `line = rgba(255,255,255,0.07)`, `line_strong = rgba(255,255,255,0.13)`
  - `text = #F3F0EA`, `text_secondary = #A6A29C`, `text_muted = #8A8680` (contraste ≥ 4.5:1)
  - `accent = #E8563F`, `accent_hover = #F26C56`, `accent_pressed = #CC4733`,
    `accent_soft = rgba(232,86,63,0.14)`
  - Primario = botón claro `#F3F0EA` con texto `#141416`; el acento se reserva para progreso,
    foco, indicador activo y estados de reproducción (~10 % de la superficie).
- Tipografía: **Manrope** (600/700/800) para títulos y display; **Inter** (400/500/600/700)
  para cuerpo, controles y metadatos; **Noto Sans JP** (OFL) como fallback al final de cada
  familia para kanji, hiragana, katakana y símbolos (los títulos japoneses deben verse, no
  como cuadrados). Escala: 11/12/13/14/16/18/22/28/36/48. Interlineado cómodo en sinopsis,
  tracking negativo ligero en display. No usar fuentes por defecto de egui. Tiempos y
  porcentajes usan anchos reservados/alineación estable (sin saltos de layout).
- Iconos: **Lucide** (TTF vectorial en `assets/icons/lucide.ttf`), un solo trazo y peso;
  prohibido usar emojis o glifos Unicode como iconos. `icons::paint` centra **ópticamente la
  tinta** del glifo (malla real) sobre el centro pedido, con prueba unitaria que lo verifica;
  no añadir compensaciones manuales dispersas (el triángulo de PLAY ya queda centrado).
- Tokens de componentes en `theme.rs`: iconos 14/16/18/20/34, botones 30/38/44, input 44,
  filtros 34, opacidades 0.62/0.42; usar los tokens antes que números mágicos nuevos.
- Espaciado en múltiplos de 4 (4/8/12/16/20/24/32/40/56/64). Radios: 6 controles pequeños,
  8 inputs/botones, 10-12 portadas/tarjetas, 16 modales. Bordes sutiles; prohibido "tarjetas
  dentro de tarjetas", bordes en cada elemento, píldoras/badges decorativos, glassmorphism,
  gradientes morados/azules, neón, estética gamer RGB, sombras de color, contadores inútiles,
  textos de bienvenida/motivación, etiquetas inventadas (Premium, Trending, HD), carruseles
  automáticos, botones inactivos y espacios desperdiciados.
- Se permiten degradados de protección de lectura **solo** sobre imágenes (héroe, miniaturas) y
  sobre las barras del reproductor. En el reproductor, el texto sobre vídeo usa
  `TEXT_ON_MEDIA_SECONDARY` (más claro que `TEXT_SECONDARY`) y degradados con alfa suficiente
  para mantener contraste ≥ 4.5:1 incluso sobre fotogramas blancos.
- Composición: navegación superior compacta (sin barra lateral), héroe cinematográfico en
  Inicio integrado con el fondo, filas horizontales con imágenes reales, cuadrícula adaptable
  en Explorar, ficha con banner panorámico + portada, lista de episodios virtualizada y
  legible para 1000+ episodios, reproductor a pantalla completa con vídeo protagonista.
- Toda la UI (textos, etiquetas, errores, tooltips) en español. Los errores explican qué pasó
  y cómo recuperarse; los estados vacíos orientan sin adornos.

## 7. Movimiento (nativo, en `src/ui/animations.rs`)

- Hover 120 ms, pulsación 80 ms, menús/transiciones 160-200 ms, cambio de pantalla 200 ms,
  aparición de controles 140 ms, zoom de portada 1.03, fade-in de imágenes 220 ms.
- Curvas: ease-out fuerte `cubic-bezier(0.23, 1, 0.32, 1)` para entradas; ease-in-out
  `cubic-bezier(0.77, 0, 0.175, 1)` para movimiento; nunca ease-in en UI.
- Animaciones basadas en tiempo (no en frames), interrumpibles (retarget desde el valor
  actual), sin mover geometría de layout, que terminen y dejen de pedir repaints.
- Opción "Movimiento reducido": duración 0 (cambios instantáneos). La reproducción de vídeo
  siempre tiene prioridad.

## 8. Rendimiento

Renderizado bajo demanda: `request_repaint` solo por interacción, animación activa, descarga
de imágenes o nuevos fotogramas/estado del reproductor. Virtualización de cuadrícula y lista
de episodios. Imágenes asíncronas con límite de concurrencia (6), caché RAM LRU configurable
y caché en disco; cancelar/ignorar solicitudes obsoletas (búsqueda con contador de generación).
Reutilizar `reqwest::Client` (pool HTTP/2). No reconstruir datos en cada frame. No inventar
cifras de rendimiento.

## 8 bis. Distribución y actualizaciones

- **Repositorio**: `github.com/aleedt6/Koma` (público). Las releases se publican con el
  workflow `.github/workflows/release.yml` al empujar una etiqueta `vX.Y.Z` (debe coincidir con
  `Cargo.toml`): calidad (`fmt`, `clippy`, `test`), `scripts/fetch-libmpv.ps1`, build release,
  firma opcional (`scripts/sign.ps1` con los secretos `WINDOWS_CERT_PFX_BASE64` y
  `WINDOWS_CERT_PASSWORD`), instalador Inno Setup (`installer/Koma.iss`), ZIP portable y
  `SHA256SUMS.txt`; assets: `Koma-Setup-<versión>.exe` (+ `.sha256`), `Koma-<versión>-portable.zip`,
  `Koma-<versión>.exe`.
- **Instalador**: Inno Setup 6+, por usuario en `%LOCALAPPDATA%\Programs\Koma` (sin UAC),
  `AppMutex=KomaAppMutex` (la app crea ese mutex con nombre en `main.rs`), desinstalador y
  relanzamiento de Koma al final de una instalación silenciosa.
- **Actualizador** (`src/services/update.rs`, sección «Actualizaciones» en Ajustes): comprueba
  `/releases/latest` en segundo plano al iniciar (sin bloquear) y bajo petición; solo acepta
  releases estables más nuevas que publicen instalador **y** `.sha256`; descarga en streaming a
  `…\updates`, verifica el SHA-256 y solo entonces lanza el instalador silencioso y cierra la
  app. Nunca se ejecuta un instalador sin verificar. La comprobación silenciosa no muestra
  errores; la manual sí.
- **Firma**: `scripts/sign.ps1` (signtool, SHA-256, sello RFC 3161). SmartScreen solo deja de
  avisar con un certificado OV/EV de una CA de confianza y reputación; no afirmar lo contrario.

## 9. Verificación obligatoria antes de entregar

```
cargo fmt
cargo check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

Pruebas de aceptación y auditoría visual en `README.md`. Cualquier prueba no realizada debe
indicarse explícitamente en la entrega.

## 9 bis. Persistencia y migraciones

- Cualquier cambio de esquema SQLite debe ser una migración aditiva nueva en
  `src/database/migrations.rs` (nunca modificar migraciones ya publicadas).
- Antes de aplicar migraciones sobre una base existente, `Database::open` crea una copia de
  respaldo `koma.db.bak-v<versión>`; no aplicar migraciones destructivas ni perder progreso.
- Las tablas de la v3 (`server_stats`, `anime_id_map`, `provider_entries`) son caché/estado
  reconstruible salvo `provider_entries`, que se regenera al abrir cada ficha.

## 10. Skills de diseño y simplificación

- **Impeccable** (oficial): instalada con `npx impeccable install --providers=opencode --project`
  en `.opencode/skills/impeccable/` y comando en `.opencode/commands/impeccable.md`. Se aplica
  antes y después de tocar interfaz (`critique`, `audit`, `clarify`, `distill`, `polish`,
  `harden`), adaptada a escritorio nativo: sin DOM, CSS ni navegador; la evidencia visual son
  capturas reales de la app en ejecución (autopilot / perfil aislado).
- **Code Simplification** (oficial): instalada con
  `npx skills add addyosmani/agent-skills --skill code-simplification` en
  `.agents/skills/code-simplification/` (registro en `skills-lock.json`). Se aplica al terminar
  una funcionalidad y antes de completar cada tarea, preservando comportamiento y seguridad.
- Referencias de diseño adicionales en `skills/` (ver `skills/README.md` con fuentes y
  licencias). Ninguna skill cambia el stack ni introduce HTML/CSS/JS.

## 11. Calidad de producto y anti-redundancia (permanente)

Estas reglas se aplican a toda funcionalidad, pantalla, componente, texto o cambio futuro:

- Todo elemento visible debe justificar su existencia.
- Prioriza las necesidades del usuario frente a los detalles de implementación.
- No expliques acciones evidentes por sí mismas.
- Evita títulos, descripciones y textos de ayuda redundantes.
- Nunca añadas texto solo para llenar espacio vacío.
- Prefiere eliminar antes que reescribir contenido innecesario.
- Evita relleno genérico de IA y lenguaje de marketing.
- Mantén los diagnósticos técnicos en los registros (`koma.log`) o en vistas avanzadas.
- Conserva los errores accionables, la accesibilidad y las advertencias esenciales.
- Evita contenedores de interfaz innecesarios y complejidad decorativa.
- Mantén un espaciado, alineación y jerarquía visual consistentes.
- Elimina el código innecesario y evita la sobreingeniería.
- Prefiere implementaciones legibles y mantenibles.
- Nunca elimines comprobaciones de seguridad al simplificar (por ejemplo, la verificación
  SHA-256 del instalador o la validación de metadatos).
- Revisa las interfaces renderizadas después de cambiar componentes de UI.
- Aplica Impeccable al crear o modificar interfaces.
- Aplica Code Simplification después de implementar funcionalidad.
- Realiza una revisión final de redundancias antes de completar cada tarea.

Antes de conservar cualquier texto visible, comprueba si el usuario necesita conocerlo, si le
ayuda a decidir o completar una acción, si previene un error relevante o si aporta información
que aún no conoce. Si no, elimínalo. Los textos visibles van en español y sin referencias
innecesarias a tecnologías, protocolos, archivos internos ni detalles de implementación.
