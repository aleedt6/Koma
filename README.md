# Koma

**Koma** es una aplicación nativa de escritorio para Windows x64 (Rust + `egui`/`eframe`/`glow` + `libmpv` vía Render API) para explorar un catálogo real de anime, consultar fichas, elegir episodios, reproducirlos dentro de la misma ventana y continuar desde donde se dejó. Toda la interfaz está en español.

> Todo el proyecto usa el nombre **Koma**: paquete y librería Rust (`koma`), binario `koma.exe`, distribución `Koma.exe`, instalador `Koma-Setup-<versión>.exe`, carpeta de datos `%APPDATA%\Koma`, caché `%LOCALAPPDATA%\Koma\cache`, base de datos `koma.db`, registro `koma.log` y variables de entorno `KOMA_*`. Si existe una instalación anterior con el nombre histórico `AnimePlayer` (`%APPDATA%\AnimePlayer`, `animeplayer.db`, `%LOCALAPPDATA%\AnimePlayer\cache` o variables `ANIMEPLAYER_*`), la primera vez se migran automáticamente los datos y la caché. La marca es la «K» bermellón `#FA5B48` + wordmark, generada a partir de `Koma.svg`.

> Las reglas arquitectónicas y visuales permanentes están en [`AGENTS.md`](AGENTS.md). Este documento describe cómo compilar, ejecutar, empaquetar y qué se ha verificado realmente.

## Stack

- **Rust estable** (MSVC, probado con 1.101), edición 2021.
- **Interfaz**: `egui` 0.38 + `eframe` 0.38 (backend `glow`, OpenGL 3.3). Todo el dibujo es propio (sin WebView, sin HTML/CSS/JS, sin Electron/Tauri, sin servidores locales ni navegadores).
- **Vídeo**: `libmpv` (v0.42, `libmpv-2.dll`) por la Render API (`mpv_render_context_render` + `MPV_RENDER_PARAM_OPENGL_FBO`) en un FBO propio compuesto con un `PaintCallback`; los fotogramas nunca pasan por la CPU.
- **Red/async**: Tokio + Reqwest (cliente HTTP/2 reutilizado), `serde`/`serde_json`.
- **Multiproveedor**: cliente JSON nativo del protocolo de addons de Stremio (`providers/stremio.rs`, `manifest`/`catalog`/`meta`/`stream`) contra el addon público AnimES; correspondencias Fribb en SQLite; sin Node, Stremio ni navegadores.
- **Persistencia**: SQLite (`rusqlite` bundled, `PRAGMA user_version` = 3, con copia de respaldo automática antes de migrar).
- **Otros**: `image` (decodificación y reducción de carátulas), `tracing` (registro), `windows-sys` (carga dinámica de la DLL y DPI).

## Requisitos

- Windows 10/11 x64 con OpenGL 3.3 (GPU o controlador compatible).
- Rust estable con toolchain `x86_64-pc-windows-msvc`.
- `vendor/mpv/libmpv-2.dll` (no versionado; se descarga con `scripts\fetch-libmpv.ps1`). En una distribución basta copiar la DLL junto a `Koma.exe`.

## Compilar y ejecutar

```powershell
cargo build --release
.\target\release\koma.exe
```

En desarrollo también funciona `cargo run --release`: la DLL se busca en `KOMA_MPV_DLL` (o el alias `ANIMEPLAYER_MPV_DLL`), junto al ejecutable, en `mpv\` junto al ejecutable, en `vendor\mpv\` (raíz del proyecto) y en el directorio de trabajo. La DLL no se versiona (123 MB supera el límite de GitHub): obtenla con `powershell -ExecutionPolicy Bypass -File scripts\fetch-libmpv.ps1`, que descarga la última build `mpv-dev-x86_64` de `shinchiro/mpv-winbuild-cmake` y extrae `libmpv-2.dll` y las cabeceras en `vendor\mpv\`.

### Distribución (`dist/`)

```powershell
cargo build --release
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\koma.exe dist\Koma.exe
Copy-Item vendor\mpv\libmpv-2.dll dist\
dist\Koma.exe
```

`dist/` contiene un único ejecutable (`Koma.exe`, con icono propio incrustado y recursos embebidos: marca, fuentes, iconos Lucide y el código de la interfaz) más `libmpv-2.dll`. No necesita instalador ni archivos adicionales.

## Qué hace la aplicación

### Áreas

- **Inicio**: héroe cinematográfico integrado con el fondo, «Continuar viendo» (si hay progreso), «Últimos episodios», «En emisión», «Populares» y «Mejor valorados» (filas con animación de carga, sin duplicados entre filas).
- **Explorar**: búsqueda con debounce y **agregada** (AnimeAV1 + proveedores externos en paralelo, deduplicada por título normalizado), respaldo de búsqueda por títulos alternativos (AniList) cuando el catálogo no encuentra nada, filtros por género, año, estado, tipo y orden en menús propios, cuadrícula virtualizada y paginación. El catálogo inicial incluye también animes en emisión de proveedores externos (hasta 1000 resultados nativos + nuevos externos); con un único filtro de género se consultan además los catálogos por género externos. Si AnimeAV1 falla, los proveedores externos mantienen la búsqueda operativa.
- **Ficha**: banner panorámico, portada superpuesta, sinopsis con «Leer más» (recorte medido), selector de temporada cuando AniList valida secuelas/precuelas, y lista de episodios virtualizada (preparada para 1000+ episodios) con estado visto/en progreso. **Progreso manual**: el botón circular a la derecha de cada episodio lo marca o desmarca como visto sin reproducirlo (el cuerpo de la fila sigue reproduciendo), y «Marcar temporada como vista» / «Desmarcar temporada» aplica a todos los episodios de la temporada abierta; al completar todos los episodios el anime pasa a «Finalizados» y al desmarcar vuelve a «En progreso».
- **Mi lista**: pestañas «Guardados», «En progreso» y «Finalizados». Al pasar el cursor por una tarjeta aparece una papelera («Quitar de Guardados / En progreso / Finalizados»): en «Guardados» quita el favorito y en «En progreso» o «Finalizados» borra el progreso del anime (episodios y estado) sin tocar los favoritos. Los estados vacíos muestran solo icono, título y «Explorar catálogo».
- **Reproductor**: vídeo a pantalla completa de la ventana (con soporte de pantalla completa real), controles propios, AniSkip, transición al siguiente episodio, volumen con rueda y OSD. **Selección automática multiproveedor**: combina embeds nativos de AnimeAV1 con streams directos del addon (proveedor base + proveedores descubiertos para la ficha), los puntúa (idioma/calidad/servidor preferidos + estadísticas locales) y aplica fallback automático con aviso «Cambiando de servidor…» conservando posición, volumen, velocidad, pistas y pantalla completa.
- **Ajustes** (icono discreto en la navegación): Movimiento reducido, Reproducción automática, Idioma preferido (Automático / Subtitulado / Español latino / Español castellano / Idioma original), Calidad preferida (Automática / 480p / 720p / 1080p / 1440p / 2160p), Usar otro idioma si falta, Servidor preferido (Automático — Mejor disponible / HLS / MP4Upload / YourUpload), Saltar contenido por tipo (Manual / Automático / Desactivado para openings, endings y recapitulaciones), Decodificación por hardware, Caché de imágenes en memoria, Descargas simultáneas, limpieza de caché local y Actualizaciones. Sin textos de ayuda redundantes: cada fila muestra solo su etiqueta y su control (la decodificación por hardware conserva «Se aplica al reiniciar.»).

### Reproductor: atajos

| Entrada | Acción |
|---|---|
| Espacio / clic simple | Reproducir / pausar |
| F / doble clic | Pantalla completa |
| Escape | Cierra el menú; si no, sale de pantalla completa |
| M | Silenciar / reactivar |
| ← / → | Retroceder / avanzar 5 s (con indicador temporal) |
| ↑ / ↓ | Volumen ±5 % (con OSD) |
| Rueda del ratón | Volumen ±5 % por muesca (0–100 %; `Point` de alta precisión acumula 40 pt por paso) |
| N / P | Episodio siguiente / anterior |
| C | Subtítulos (con indicador) |
| S | Saltar el contenido AniSkip activo (opening / ending / resumen) |
| F12 | Guardar captura interna de la ventana en `%APPDATA%\Koma\screenshots\` |

Los atajos se ignoran si hay un campo de texto enfocado y no revelan los controles cuando solo muestran un OSD (volumen, subtítulos, saltos). Los controles se ocultan a los ~2,5 s de inactividad y permanecen visibles si el puntero está sobre ellos o hay un menú abierto.

### AniSkip

- Fuente: **AniSkip v2** (`/v2/skip-times/{malId}/{episodio}` y `/v2/relation-rules/{malId}` para redirigir la numeración entre temporadas). `animeId` = MAL id validado por AniList; si no hay MAL id o tiempos reales, no se muestra nada.
- Los intervalos se validan contra la duración real del vídeo (se descartan no finitos, invertidos, menores de 2 s, fuera del episodio o con final > duración + 5 s; los finales ligeramente posteriores se recortan) y se deduplican.
- Caché en SQLite: `skip_times` (7 días) y `skip_rules` (30 días).
- La consulta es asíncrona tras cargar el vídeo (nunca bloquea el arranque), se cancela al cambiar de episodio y su ausencia o fallo no muestra errores.
- Modos por tipo, persistidos en `settings`: **Manual** (por defecto: botón flotante durante todo el intervalo), **Automático** (salta al entrar en el intervalo; si el reproductor está en pausa ofrece el botón) y **Desactivado**.
- El botón flotante «Saltar opening / ending / resumen» está abajo a la derecha, es visible aunque los controles estén ocultos, se coloca encima de la tarjeta de siguiente episodio si coinciden y conserva el estado pausa/reproducción (solo hace `seek`).
- Sin saltos duplicados: un intervalo ya saltado no se vuelve a saltar solo; si el usuario retrocede manualmente tras un salto automático, ese intervalo queda suprimido hasta cambiar de episodio.

### Siguiente episodio y reproducción automática

- En los últimos 15 s, con autoplay activo y siguiente episodio disponible, aparece una tarjeta compacta abajo a la derecha («Siguiente episodio», número, cuenta atrás, «Reproducir ahora» y cancelar). La cuenta atrás se detiene con la pausa y se oculta al retroceder fuera del tramo.
- Cancelar se respeta durante el resto del episodio; al terminar se muestra «Fin del episodio» con «Siguiente episodio», «Volver a ver» y «Volver a la ficha» (o «Volver a la ficha» y «Volver a ver» si no hay siguiente episodio).
- Se precargan solo los embeds (metadatos) del siguiente episodio, nunca el vídeo.
- El fin real se detecta con `MPV_EVENT_END_FILE` (motivo EOF) validando que la posición no sea muy anterior a la duración; un EOF prematuro se trata como fallo de servidor (cambio de servidor/reintento). Eventos STOP, errores o cambios manuales no cuentan como fin.
- Al avanzar se conservan pantalla completa, volumen, silencio, velocidad, pista de audio, subtítulos y servidor preferido. Si no hay siguiente episodio no se inicia otro anime.

### Volumen y OSD

- Rueda del ratón sobre toda el área de reproducción: ±5 % por muesca (0–100 %). Las muescas `Line` producen exactamente un paso; los dispositivos de alta precisión (`Point`) acumulan hasta 40 pt por paso. No se captura con menús o paneles abiertos.
- Subir el volumen estando en silencio restaura el audio; bajarlo no lo silencia.
- El volumen se sincroniza entre rueda, deslizador, teclado, botón de silencio, mpv y SQLite (y se conserva entre episodios y reinicios).
- OSD único de volumen: icono según nivel/silencio, barra horizontal en color de acento con transición suave y porcentaje alineado a la derecha, en una píldora oscura translúcida; aparece con suavidad, reinicia su temporizador con cada cambio y desaparece ~1 s después **sin mostrar los controles**.

### Diseño y movimiento

- Identidad **Koma**: marca «K» bermellón (`#FA5B48`, rasterizada de `Koma.svg` a `assets/brand/koma-mark-*.png`) y wordmark «Koma» en Manrope ExtraBold junto a ella en la navegación; icono de ventana (`assets/icons/koma-256.png`) e icono del ejecutable (`assets/icons/koma.ico`, incrustado con `winresource`). `src/ui/brand.rs` centraliza el nombre, la textura de la marca y el icono.
- Identidad grafito cálido + Bermellón japonés (`#E8563F`); todos los colores viven en `src/ui/theme.rs`.
- Tipografía: Manrope (títulos), Inter (cuerpo) y Noto Sans JP como fallback final para kanji, hiragana y katakana (los títulos japoneses se ven correctamente).
- Iconos Lucide vectoriales; `icons::paint` centra ópticamente la tinta real del glifo sobre el punto pedido (probado por prueba unitaria para todos los iconos usados y varios tamaños).
- Animaciones basadas en tiempo, interrumpibles y con opción «Movimiento reducido» (duración 0).
- Tiempos y porcentajes usan anchos reservados para evitar saltos de layout.
- El chrome del reproductor usa degradados de protección y el token `TEXT_ON_MEDIA_SECONDARY` para mantener contraste ≥ 4.5:1 incluso sobre fotogramas blancos.

### Persistencia

- Directorio de datos: `%APPDATA%\Koma` (base de datos `koma.db`, `logs\koma.log`, `screenshots\`).
- Caché reconstruible: `%LOCALAPPDATA%\Koma\cache` (imágenes y respuestas); actualizaciones descargadas en `%LOCALAPPDATA%\Koma\updates`.
- **Migración desde AnimePlayer**: si `%APPDATA%\Koma` no existe y sí `%APPDATA%\AnimePlayer`, se mueve el directorio (y la caché) y se renombra `animeplayer.db` → `koma.db` (con sus `-wal`/`-shm`); si el movimiento fallara (p. ej. otra instancia con la base abierta), se sigue usando la carpeta antigua para no perder nada. La migración está cubierta por la prueba unitaria `migra_directorio_y_base_de_datos_heredados`.
- Tablas: `settings`, `favorites`, `anime_state`, `episode_progress`, `metadata_cache`, `catalog_cache`, `provider_links`, `skip_times`, `skip_rules`, `migrations`, `server_stats`, `anime_id_map`, `provider_entries` (`PRAGMA user_version`; migraciones aditivas v1, v2 y v3). Antes de migrar una base existente se guarda una copia `koma.db.bak-v<versión>` junto a ella; actualizar el catálogo nunca borra el progreso personal.
- **Multiproveedor**: `anime_id_map` guarda las correspondencias Fribb (`anime-list-full.json`, TTL 7 días, descarga en segundo plano); `provider_entries` asocia cada ficha canónica con sus proveedores externos; `server_stats` acumula intentos, éxitos, errores, interrupciones, tiempo hasta el primer fotograma, buffering y resoluciones por proveedor/servidor. Los animes solo externos usan un `anime_id` sintético canónico (título normalizado + año + formato) y un slug `proveedor:id`, por lo que su progreso, favoritos y «Continuar viendo» funcionan igual que los nativos.
- `KOMA_DATA_DIR` (o el alias `ANIMEPLAYER_DATA_DIR`) aísla datos y caché en una carpeta propia (perfiles de prueba); `KOMA_LOG` (o `ANIMEPLAYER_LOG`) ajusta el filtro de `tracing`.

## Proveedores de datos

| Uso | Proveedor | Notas |
|---|---|---|
| Catálogo, búsqueda, filtros, ficha, episodios, últimos episodios | API no oficial de AnimeAV1 (`https://animeav1.ahmedrangel.com/api`) | Verificado el 2026-12-31. Búsqueda/filtros vía `/search/by-url?url=<catálogo>`, ficha `/anime/{slug}`, fuentes `/anime/{slug}/{episodio}`, últimos `/list/latest-episodes`. |
| Metadatos complementarios (banner, títulos, géneros, nota, estudio, relación de temporadas, MAL id) | AniList GraphQL (`https://graphql.anilist.co`) | Asociado por `idMal` y validado por título normalizado/títulos alternativos, año, formato y número de episodios; si la coincidencia es ambigua se conservan solo los datos de AnimeAV1. |
| Tiempos de salto | AniSkip v2 (`https://api.aniskip.com`) | Solo con MAL id y duración reales; nunca se inventan tiempos. |
| Streams | Zilla (HLS), MP4Upload, YourUpload | Ver abajo. |
| Catálogo, ficha y streams externos | Addon Stremio AnimES (`https://eb33844c60da-animeflv-stremio-addon.baby-beamup.club`) | Cliente JSON nativo (manifest/catalog/meta/stream). Proveedores verificados en vivo (2027-01-01): **TioAnime**, **Henaojara**, **Latanime** y **PorygonSubs** (catálogo/ficha/streams); AnimeAV1 se mantiene nativo y además aporta streams cruzados el addon. **Apotoxin Fansub** solo aparece en streams del addon para Detective Conan (consulta de prueba sin streams; no verificada como fuente independiente). **JKAnime** (403 desde el servidor del addon, JKPlayer con JS/cifrado), **MonosChinos** (scrapers con JS/Cloudflare/CryptoJS) y **AnimeJL** (`animejl.com` 403, embeds con anti-bot) no se integraron; se documentan como pendientes/incompatibles sin afirmar que funcionen. |
| Correspondencias de identidad | Fribb anime-lists (`anime-list-full.json`) | Descargado en segundo plano y almacenado en SQLite (34 294 entradas verificadas); TTL 7 días; usado para cruzar MAL/AniList/Kitsu/AniDB/IMDb/TMDB. |

Resolución de streams:

- **MP4Upload** y **YourUpload**: se extrae la URL `.mp4` directa de la página del embed (sin ejecutar JavaScript).
- **HLS (Zilla)**: se deriva el `.m3u8` y se comprueba la disponibilidad del primer segmento. En el entorno verificado (2026-12-31) los segmentos responden 403 de Cloudflare sin navegador, por lo que la sonda lo descarta y se usa otro servidor; si el HLS es accesible se reproduce con normalidad (requiere `Referer`/`Origin`/UA de navegador).
- **Voe, Byse, StreamTape, UPNShare**: dependen de JavaScript/Cloudflare/anti-bot; se descartan como fuentes si no se obtiene un archivo multimedia directo. Nunca se pasa HTML/iframe a libmpv ni se elude DRM o controles de acceso.
- Selección automática en segundo plano con preferencia de audio (SUB por defecto, DUB opcional), reintentos limitados, cambio de servidor ante error, renovación de enlaces caducados y conservación de la posición al cambiar de servidor.

## Repositorio, actualizaciones e instalador

- **Repositorio**: <https://github.com/aleedt6/Koma> (público).
- **CI de releases** (`.github/workflows/release.yml`): al empujar una etiqueta `vX.Y.Z` (que debe coincidir con la versión de `Cargo.toml`) se ejecutan `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, se descarga libmpv con `scripts/fetch-libmpv.ps1`, se compila `cargo build --release --locked`, se firma si hay certificado configurado, se genera el instalador con Inno Setup (`installer/Koma.iss`) y el ZIP portable, se calculan las sumas SHA-256 y se publica la release con `gh release create`:
  - `Koma-Setup-<versión>.exe` (instalador recomendado), `Koma-Setup-<versión>.exe.sha256`, `Koma-<versión>-portable.zip`, `Koma-<versión>.exe` y `SHA256SUMS.txt`.
- **Instalador** (`installer/Koma.iss`, Inno Setup 6+): instalación **por usuario** (`%LOCALAPPDATA%\Programs\Koma`, sin UAC; si se ejecuta como administrador puede instalar en Archivos de programa), accesos directos en Inicio y opcionalmente en el escritorio, desinstalador y `AppMutex=KomaAppMutex` (la app mantiene ese mutex con nombre para que el instalador detecte una instancia abierta). Compilación local:
  ```powershell
  ISCC.exe installer\Koma.iss /DAppVersion=1.0.0 /DSourceDir=..\staging   # staging: Koma.exe + libmpv-2.dll
  ```
- **Actualización automática** (`src/services/update.rs`, sección «Actualizaciones» en Ajustes):
  - Al iniciar (a los ~4 s, en segundo plano y sin bloquear) se consulta `https://api.github.com/repos/aleedt6/Koma/releases/latest`. Si hay una versión estable mayor que la instalada y publica `Koma-Setup-<versión>.exe` con su `.sha256`, se muestra un aviso discreto («Nueva versión X disponible · Ajustes › Actualizaciones»).
  - En Ajustes › Actualizaciones se muestra la versión instalada y el estado; «Buscar actualizaciones» comprueba a mano (los errores solo se muestran en ese caso) e «Instalar actualización» descarga el instalador en streaming en `%LOCALAPPDATA%\Koma\updates`, **verifica el SHA-256 contra el archivo `.sha256` publicado** (si falta o no coincide, no se ejecuta nada), guarda progreso y ajustes, lanza el instalador en modo silencioso (`/VERYSILENT /SUPPRESSMSGBOXES /NORESTART`) y cierra la app; el instalador vuelve a abrir Koma al terminar. Las releases sin `.sha256` o sin instalador se rechazan.
- **Firma de código** (`scripts/sign.ps1`): firma con `signtool.exe` (Authenticode, SHA-256, sello de tiempo RFC 3161). En CI se activa si existen los secretos `WINDOWS_CERT_PFX_BASE64` (`.pfx` en base64) y `WINDOWS_CERT_PASSWORD`; en local se usan `KOMA_PFX_PATH` / `CERT_PASS` o el parámetro `-PfxPath`. **Importante sobre SmartScreen**: el aviso de Windows solo desaparece con un certificado de firma de código emitido por una CA de confianza (OV/EV, con verificación de identidad y coste anual) y reputación acumulada; un certificado autofirmado sirve para probar el flujo de firma, pero no elimina el aviso en otros equipos. Con los secretos configurados, el pipeline firma `Koma.exe` y el instalador sin cambios de código.
- **Publicar una versión**: actualizar `version` en `Cargo.toml`, confirmar (`git commit`), crear la etiqueta `vX.Y.Z` y empujarla (`git push origin vX.Y.Z`); el workflow construye y publica la release.

## Estructura del proyecto

```
.github/workflows/        CI de releases (calidad, build, firma opcional, instalador, release)
installer/Koma.iss        instalador de Inno Setup (por usuario, AppMutex, desinstalador)
installer/LEEME.md        guía breve para el usuario que se instala como LEEME.md
scripts/                  fetch-libmpv.ps1 (descarga libmpv) y sign.ps1 (firma Authenticode)
.opencode/skills/         skill oficial Impeccable (instalada con npx impeccable install)
.agents/skills/           skill oficial Code Simplification (instalada con npx skills add)
src/
  main.rs                 arranque de eframe, registro, mutex de instancia y tamaño de ventana
  app.rs                  estado central, eventos, orquestación de reproductor, AniSkip, autoplay y actualizaciones
  core/                   configuración persistida (incl. modos AniSkip), errores, eventos
  database/               SQLite (migraciones v1/v2/v3 con respaldo, progreso, favoritos, cachés, stats, identidad)
  models/                 modelos de AnimeAV1/AniList/AniSkip y validación de intervalos
  providers/              clientes HTTP y parsers (animeav1, anilist, aniskip, streams, stremio/addon AnimES)
  services/               catálogo de Inicio, búsqueda agregada, aggregator (fusión multproveedor), scoring, identity (Fribb), imágenes (LRU + disco), red, rutas (con migración), caché AniSkip, update (actualizador GitHub)
  player/                 mpv.rs (FFI dinámico), renderer.rs (FBO + shader OpenGL), playback.rs (sesión)
  ui/                     theme, typography, icons, animations, paint, brand (marca Koma e icono)
    components/           botones, tarjetas, inputs, menús y popovers propios
    screens/              shell (navegación + ajustes modal), home, explore, detail, mylist, player
assets/                   marca Koma (brand/, icons/koma*.png|ico), fuentes (Manrope, Inter, Noto Sans JP) e iconos Lucide con sus licencias
tests/fixtures/           respuestas reales de AnimeAV1, AniList, AniSkip y embeds para pruebas sin red
vendor/mpv/               libmpv-2.dll + cabeceras (no versionado; scripts/fetch-libmpv.ps1)
examples/                 herramientas de desarrollo (probe, mpv_probe, autopilot)
skills/                   referencias de diseño adaptadas a egui (ver skills/README.md)
```

## Verificación

### Comandos (build final 1.2.0, 2027-01-01)

| Comando | Resultado |
|---|---|
| `cargo fmt` / `cargo fmt -- --check` | Correcto, sin cambios pendientes. |
| `cargo check` y `cargo check --all-targets` | Correcto, 0 errores y 0 avisos. |
| `cargo clippy --all-targets -- -D warnings` | Correcto, 0 avisos. |
| `cargo test` | **102 pruebas superadas, 0 fallidas** (unidad de la librería; 0 en el binario; 0 doc-tests). Usan fixtures reales de AnimeAV1, AniList, AniSkip, embeds y del addon Stremio; no requieren red. |
| CI de GitHub Actions (`.github/workflows/release.yml`, `windows-latest`) | `fmt --check`, `clippy --all-targets -- -D warnings`, `test`, descarga de libmpv, `cargo build --release --locked`, Inno Setup, portable ZIP, sumas SHA-256 y publicación: **correcto en v1.0.0, v1.0.1, v1.0.2, v1.1.0, v1.1.1, v1.1.2, v1.1.3 y v1.2.0**. |
| `cargo build --release` local | Correcto (~46,7 s con LTO). `target\release\koma.exe` 28 716 032 bytes (27,39 MB) con icono Koma incrustado. |
| Empaquetado `dist\` | `dist\Koma.exe` + `dist\libmpv-2.dll`; instalador `Koma-Setup-1.2.0.exe` 45,16 MB; portable `Koma-1.2.0-portable.zip` 60,86 MB. |
| Prueba de humo del release | `Koma.exe` instalado arranca con su propia DLL: el registro muestra «Koma 1.0.0 iniciando…» / «Koma listo: sección inicial Home, motor libmpv: creado» y, tras la actualización automática, «Koma 1.0.2 iniciando…». |

Pruebas unitarias destacadas: parseo de catálogo/ficha/streams reales del addon Stremio, rechazo de torrents/HTML y aceptación de URLs directas con `Referer`/`User-Agent`, detección de idioma/calidad, IDs canónicos estables y deduplicación por título normalizado, validación de coincidencias sin mezclar temporadas/remakes/películas, fusión de episodios faltantes y unión de fuentes de varios proveedores sin repetir URL, preferencias de idioma/calidad y filtrado estricto, ranking con fuentes nuevas neutras frente a historial malo/bueno, búsqueda unificada con AnimeAV1 caído, descarte de fuentes no compatibles, migración v3 con copia de respaldo `koma.db.bak-v2`, estadísticas locales de servidores, mapa de identificadores Fribb y entradas de proveedores; además de validación y deduplicación de intervalos AniSkip, reglas de relación entre temporadas, parseo de respuestas reales, caché SQLite con TTL, migraciones idempotentes, modos de salto en configuración, ordenación/validación de proveedores y streams, similitud y validación de metadatos, curvas de animación, formato de tiempo, centrado óptico de los 25 iconos usados en tamaños 14/18/24 px, conversión de rueda a pasos de volumen (una muesca `Line` = un paso; `Point` acumula 40 pt por paso; gesto grande = pasos exactos sin multiplicar), centrado vertical del placeholder y del icono del campo de búsqueda, centrado por línea de `wrapped_text_centered`, interactividad del modal de Ajustes (interruptor, desplegable con su popup por encima del modal, clic fuera que cierra sin dejar el fondo por encima del modal), respuesta de `slider_in_rect` a un clic simple (50 % del ancho → valor 50 y `clicked()`), comparación de versiones y evaluación de releases del actualizador (con instalador/checksum, sin ellos, borradores/preliminares), verificación SHA-256, migración de directorios y base de datos heredados (`AnimePlayer` → `Koma`, incluida la caché cuyo padre aún no existe), y progreso manual: marcar episodios como vistos (avance de `last_episode`, cálculo de `completed`, paso a «Finalizados»), desmarcar (vuelta a «En progreso», recálculo de `last_episode` o `NULL` si no queda actividad), creación del estado sin progreso previo, `remove_anime_progress` (borra episodios y estado sin tocar favoritos) y la papelera de las tarjetas (`papelera_en_hover_no_abre_la_ficha`: mover el cursor sobre la papelera y pulsarla la activa sin abrir la ficha; un clic normal en la tarjeta sí la abre).

### Pruebas de aceptación y auditoría visual

Recorrido automatizado de extremo a extremo con `examples/autopilot.rs` (build de depuración, red real, SQLite real, libmpv real y capturas internas de egui; sin inyectar entrada). Capturas y registros en `%TEMP%\opencode\shots\`.

1. **Catálogo y navegación** — Inicio (héroe, «Últimos episodios», «En emisión», «Populares», «Mejor valorados»), Explorar (catálogo, búsqueda «attack on titan» con respaldo de títulos alternativos → 16 resultados, filtros, estados vacíos), Ficha de *Sousou no Frieren* (banner, portada, sinopsis con «Leer más», selector de temporada, episodios) y Mi lista (Guardados / En progreso / Finalizados y estado vacío). Correcto.
2. **Reproducción real** — MP4Upload (SUB) AV1/AAC 1920×1080 pintado por libmpv en FBO OpenGL dentro de la ventana; pausa/reanudación, barra de progreso, menú de configuración del reproductor abierto por encima de su botón y sin recortes, pantalla completa y vuelta. Correcto.
3. **AniSkip (datos reales de Frieren, ep. 1–3)**:
   - Manual: botón flotante «Saltar opening» visible con los controles ocultos; salto manual registrado 5,6 s → 93,2 s. En el tramo final, botón «Saltar ending» apilado encima de la tarjeta de siguiente episodio; salto manual 1549,9 s → 1559,9 s.
   - Automático: opening del ep. 2 saltado solo 6,6 s → 96,6 s; retroceso manual a 25 s sin volver a saltar (la reproducción sigue dentro del intervalo, sin línea de salto nuevo); opening del ep. 3 saltado solo 1,4 s → 91,3 s.
   - Modos por tipo guardados y reflejados en Ajustes (Openings: Automático, Endings: Desactivado, Recapitulaciones: Manual).
4. **Siguiente episodio y fin real** — Tarjeta «Siguiente episodio» con número y cuenta atrás («Comienza en 11 s», «Comienza en 6 s») y «Reproducir ahora»; cancelar la oculta y se respeta al llegar al final; con autoplay cancelado, tras el EOF real se muestra «Fin del episodio» (Siguiente episodio / Volver a ver / Volver) sin iniciar otro anime; con autoplay activo, el EOF real del ep. 2 carga el ep. 3 en la misma ventana (registro: «cargando stream MP4Upload (SUB) …», «vídeo listo: 1920x1080»). Correcto.
5. **Volumen y OSD** — OSD de volumen al 70 % (icono `volume-2`) y al 35 % silenciado (icono `volume-x`): píldora oscura translúcida, barra en color de acento, porcentaje alineado a la derecha y controles del reproductor ocultos. Correcto.
6. **Persistencia y reanudación entre reinicios** — Con el mismo perfil: Inicio muestra «Continuar viendo» (Frieren, «Episodio 3 · 22:20 restantes»); la ficha muestra «Continuar · Episodio 3», episodios 1 y 2 como «Visto» y el ep. 3 en «2:10 / 24:30»; al continuar, el registro indica «cargando stream … (inicio 130.0s)» y el reproductor muestra el fotograma real pausado en «2:10 / 24:30». Correcto.
7. **Matriz de tamaños y escalado** (6 capturas por variante: Inicio, Explorar, Ficha, Ajustes, Reproductor y Mi lista; todas las variantes con `exit=0`, 6/6 capturas y sin timeouts). Las correcciones posteriores (puntos 9–12) son independientes del tamaño y se re-verificaron a 1280×720 (7 capturas, `shots/koma_layout/`, incluida `L4_settings` con el modal de Ajustes rediseñado y `L7_explore_empty`) y con pruebas unitarias, sin repetir la matriz completa:

   | Variante | Ventana física | Lógicos | Resultado |
   |---|---|---|---|
   | 1280×720 | 1280×720 | 1280×720 | Sin recortes; Ajustes con scroll interno; 6 columnas en Explorar. |
   | 1366×768 | 1366×768 | 1366×768 | Sin recortes; 7 columnas. |
   | 1600×900 | 1600×900 | 1600×900 | Sin recortes; 8 columnas. |
   | 1920×1080 | 1920×1080 | 1920×1080 | Sin recortes; 9 columnas. |
   | 2400×1300 | 2400×1300 | 2400×1300 | Contenido centrado a ancho máximo; héroe y banner a sangre. |
   | 1080p al 150 % | 1920×1080 | 1280×720 | Nítido, sin recortes. |
   | 1440p al 125 % | 2560×1440 | 2048×1152 | Nítido, sin recortes; Ajustes completo. |
   | 1440p al 200 % | 2560×1440 | 1280×720 | Equivalente lógico a 4K al 200 %; nítido, sin recortes. |

8. **Contraste y centrado óptico** — El chrome del reproductor (subtítulo «Episodio 1 de 28», tiempo total «/ 25:59» y pista de progreso) se comprobó sobre un fotograma completamente blanco en 1280×720, 1366×768, 1080p@150 % y 1440p@200 %; tras reforzar los degradados y usar `TEXT_ON_MEDIA_SECONDARY` es legible en todos. El botón de reproducción circular, el icono del botón AniSkip y la fila de controles se revisaron ampliados; el centrado de tinta de todos los iconos está además cubierto por prueba unitaria.
9. **Centrado de estados vacíos y campo de búsqueda (corrección posterior a la primera prueba real)** — Se corrigieron dos desalineaciones detectadas al usar la app:
   - El texto descriptivo de los estados vacíos/de error estaba alineado a la izquierda dentro de su caja (Mi lista, Explorar sin resultados, y errores de Inicio/Explorar/Ficha) y el botón quedaba desplazado a la izquierda. Ahora el texto se centra por línea con `components::wrapped_text_centered` y los botones se colocan en un contenedor `top_down(Align::Center)`; en Explorar la fila de botones usa los anchos reales medidos con `Button::measure`. Verificado en las capturas `L6_mylist.png` y `L7_explore_empty.png` (1280×720): icono, título, descripción y botón comparten el mismo eje central.
   - En el campo de búsqueda, el placeholder y el texto escrito quedaban pegados al borde superior mientras el icono estaba centrado (en egui 0.38, `.frame(Frame::NONE)` hacía que se ignorara `.margin(...)`). Ahora el margen interior va dentro del propio `Frame` y el campo usa `min_size` con la altura completa; el placeholder, el texto escrito (capturas `L2_explore.png` y `L7_explore_empty.png`, ampliadas al 300 %) y el icono comparten el eje vertical del campo. Cubierto por la prueba unitaria `campo_de_busqueda_centra_texto_e_icono`.
10. **Ajustes utilizables (corrección tras la prueba real)** — Con el modal abierto no se podía seleccionar nada en los desplegables y la barra de scroll se superponía a los controles:
    - **Desplegables ocultos**: el modal estaba en `Order::Tooltip` y los popups de `ComboBox` (egui) se dibujan en `Order::Foreground`, por debajo del modal; al pulsar «Servidor preferido», «Caché de imágenes en memoria» o «Descargas simultáneas» la lista se abría detrás y no se veía ni se podía elegir. Ahora el modal usa `Order::Foreground` (creado después del fondo atenuado), de modo que los popups se apilan por encima. Verificado con ratón real sobre `dist\Koma.exe` (ventana en el monitor secundario LG): clic en el desplegable → aparece sobre el modal con «Automático / HLS / MP4Upload / YourUpload» → clic en «YourUpload» → el combo muestra la opción y se persiste en SQLite (`"preferred_server":"YourUpload"`). Cubierto por la prueba unitaria `modal_de_ajustes_permite_toggles_y_desplegables`.
    - **Scrollbar superpuesta**: el cuerpo del modal se ajustó a 564 px dentro de un área de scroll de 580 px, dejando una franja de 16 px a la derecha donde flota la barra sin tapar textos ni controles; la cabecera («Ajustes» + ✕) y el pie («Koma» + versión y «Listo») quedan fijos y solo se desplaza el cuerpo. Verificado a 1440×900 y 1280×720 (capturas `koma-probe8` y `koma_layout/L4_settings.png`): rueda del ratón sobre el cuerpo → aparece el contenido inferior («Datos», «Actualizaciones») y el pie sigue visible. En 1.1.3 el cuerpo se compactó (sin descripciones redundantes) y a 1440×900 cabe entero; a 1280×720 mantiene el scroll interno con cabecera y pie fijos.
11. **Búsqueda con un clic en la barra de progreso (corrección tras la prueba real)** — Antes solo se hacía `seek` al arrastrar y soltar (`drag_stopped`): un clic simple en un minuto concreto actualizaba el valor del deslizador pero no movía la reproducción, por lo que había que mantener pulsado y arrastrar. Ahora `view_player` también hace `seek_absolute` con `response.clicked()`. Verificado con ratón real sobre `dist\Koma.exe` (One Piece ep. 1, 25:00): clic en el centro de la barra → salto a 12:31 / 25:00, barra al 50 %, burbuja «12:30» y fotograma actualizado (captura `koma-seek2/captura-001.png`). Cubierto por la prueba unitaria `slider_responde_a_un_clic_simple`.
12. **Marca Koma** — Navegación con la marca «K» (`#FA5B48`, rasterizada de `Koma.svg`) + wordmark «Koma»; título de ventana «Koma»; icono de ventana e icono del ejecutable (extraído con `ExtractAssociatedIcon` y comparado visualmente); pie de Ajustes con «Koma» y la versión instalada. Verificado en las capturas del autopilot (`shots/koma_layout/`) a 1280×720 y en las capturas internas del release (`koma-probe*`).
13. **Repositorio, CI y releases** — Repositorio público <https://github.com/aleedt6/Koma> (rama `main`, etiquetas `v1.0.0`, `v1.0.1`, `v1.0.2`, `v1.1.0`, `v1.1.1`, `v1.1.2`, `v1.1.3`, `v1.2.0`). Las ocho releases fueron construidas y publicadas por el workflow de GitHub Actions sin errores; la última (`v1.2.0`) publica `Koma-Setup-1.2.0.exe` (45,16 MB), `Koma-Setup-1.2.0.exe.sha256`, `Koma-1.2.0-portable.zip` (60,86 MB), `Koma-1.2.0.exe` (27,41 MB) y `SHA256SUMS.txt`. La actualización desde la 1.0.2 instalada a la 1.1.0 la hizo el propio usuario desde la app; las actualizaciones posteriores (1.1.1 a 1.2.0) no se aplicaron a su instalación desde fuera.
14. **Instalador y migración de datos** — Se descargó `Koma-Setup-1.0.0.exe` de la release, se comprobó su SHA-256 contra el `.sha256` publicado y se instaló en silencio (`/VERYSILENT /SUPPRESSMSGBOXES /NORESTART`, sin UAC) en `%LOCALAPPDATA%\Programs\Koma` (Koma.exe, libmpv-2.dll, LEEME.md, desinstalador); el instalador arrancó Koma 1.0.0 al terminar. Al primer arranque se migraron `%APPDATA%\AnimePlayer` → `%APPDATA%\Koma` y `animeplayer.db` → `koma.db` (372 736 bytes, mismos datos): la ventana mostró «Continuar viendo · Maoyuu Maou Yuusha · Episodio 3 · 19:52 restantes» y los ajustes del usuario (caché 512 MB, descargas 6), y el registro pasó a `%APPDATA%\Koma\logs\koma.log`. Fallo detectado y corregido en 1.0.1: la caché (`%LOCALAPPDATA%\AnimePlayer\cache`) no se movía porque el directorio padre del destino (`%LOCALAPPDATA%\Koma`) aún no existía; ahora `migrate_dir` lo crea antes de mover (prueba unitaria `migra_directorio_y_base_de_datos_heredados`) y las 276 imágenes heredadas quedaron en `%LOCALAPPDATA%\Koma\cache\images`.
15. **Actualización automática de extremo a extremo** — Koma 1.0.0 instalado (perfil real, ventana en el monitor LG) detectó la versión nueva al iniciar y la sección «Actualizaciones» mostró «Al día · versión 1.0.0 instalada.» frente a v1.0.0 y «Instalar actualización» en cuanto se publicó v1.0.2. Prueba completa con una instancia 1.0.0 instalada (perfil aislado, ventana en el LG): clic real en «Instalar actualización» → botón deshabilitado mientras descarga → el registro muestra «actualización: instalador lanzado (…\updates\Koma-Setup-1.0.2.exe)» y «Koma cerrado» → 7 s después «Koma 1.0.2 iniciando (datos: …)» y «Koma listo: sección inicial Home, motor libmpv: creado»: el instalador silencioso reemplazó los archivos y volvió a abrir Koma. El SHA-256 del instalador descargado (`591e1261…b78b3b2`) coincide con el publicado y `Koma.exe` instalado quedó actualizado (28 049 408 bytes). Además, en 1.0.2 se corrigió un fallo de orden de capas descubierto al probar el modal: al cerrarlo con un clic fuera, el fondo (`Order::Foreground`) quedaba marcado por encima del modal y en aperturas posteriores lo oscurecía y le robaba los clics; ahora el fondo va en `Order::Middle` y los avisos en `Order::Tooltip`, con la prueba unitaria `modal_de_ajustes_permite_toggles_y_desplegables` ampliada (clic fuera → reabrir → el interruptor sigue respondiendo).
16. **Firma de código (pipeline)** — `scripts/sign.ps1` se probó con un certificado autofirmado temporal: `signtool` firmó una copia del instalador (Authenticode SHA-256 + sello RFC 3161) y `Get-AuthenticodeSignature` mostró firma y sello presentes con estado `UnknownError` por raíz no confiable (lo esperable con un autofirmado). En CI los pasos de firma se omitieron porque no hay secretos de certificado configurados: los artefactos publicados van **sin firmar**.

17. **Progreso manual: episodios, temporada completa y quitar de Mis listas (v1.1.0)** — Nuevo script `marks` del autopilot (perfil aislado, 8 capturas en `shots/koma_marks/`, sin tocar la instalación del usuario):
    - Ficha antes/después de `toggle_detail_episode_watched(1)`: la fila 1 pasa a «Visto» con check verde y el botón principal cambia a «Continuar · Episodio 2»; el anime aparece en «Mi lista › En progreso» («Episodio 1 · TV Anime»).
    - «Marcar temporada como vista» (`set_detail_season_watched(true)`): las 28 filas quedan vistas, el botón cambia a «Desmarcar temporada», el botón principal pasa a «Ver de nuevo», aviso «Temporada marcada como vista · 28 episodios» y el anime aparece en «Finalizados» («28 episodios · TV Anime»).
    - `toggle_detail_episode_watched(28)` tras la temporada completa: el anime vuelve a «En progreso» con «Episodio 27 · TV Anime»; «Desmarcar temporada» deja todas las filas sin marcar; quitar el progreso (`remove_anime_progress`, mismo flujo que la papelera) deja «En progreso» vacío con su estado vacío centrado.
    - En la ficha, el botón de visto de cada fila y el botón de temporada se añadieron con el patrón de botones propios ya usado en la app; las capturas confirman su colocación (cabecera de episodios: «Marcar temporada como vista» junto al selector de temporada; botón circular tenue/verde a la derecha de cada episodio).
    - **Corrección en 1.1.1 (papelera al pulsar abría la ficha)**: en 1.1.0 la papelera de las tarjetas solo se creaba mientras la tarjeta estaba en hover; al mover el cursor sobre la propia papelera, egui solo marca como «hovered» el widget interactivo superior, la tarjeta dejaba de estarlo, la papelera desaparecía y el clic caía en la tarjeta abriendo la ficha. Ahora el widget de la papelera se crea siempre (aunque solo se pinte con la tarjeta o el botón en hover/foco), de modo que al entrar en ella sigue visible y recibe el clic; se aplicó también a la papelera de «Guardados», que tenía el mismo patrón. Verificado con la prueba unitaria `papelera_en_hover_no_abre_la_ficha` (hover en tarjeta → mover a la papelera → clic: 1 clic en papelera, 0 en la tarjeta; clic en la tarjeta: 1 clic en tarjeta).

18. **Copiar y pegar en la app (v1.1.2)** — eframe se compilaba con `default-features = false` y solo `glow` + `default_fonts`, así que faltaba su rasgo `clipboard` (`egui-winit/clipboard`): los atajos Ctrl+C/Ctrl+X/Ctrl+V no llegaban a los `TextEdit` (no se podía pegar un título en la búsqueda). Ahora `eframe` incluye `clipboard` (dependencias añadidas: `arboard`, `clipboard-win`; sin WebView ni navegador). Verificado con teclado real inyectado (`keybd_event`) sobre el release en un perfil aislado (ventana en el monitor LG): clic en Explorar → clic en el campo de búsqueda → `Ctrl+V` con «Frieren» en el portapapeles → el campo muestra «Frieren», el debounce lanza la búsqueda y la cuadrícula muestra «2 resultados» (`Sousou no Frieren 2nd Season` y `Sousou no Frieren`; captura interna `clip-profile/data/screenshots/captura-001.png`); después `Ctrl+A` + `Ctrl+C` con el portapapeles puesto a «SIN-COPIAR» devuelve «Frieren» al portapapeles.

19. **Auditoría integral de calidad, simplificación y limpieza (v1.1.3)** — Pasada con las skills oficiales **Impeccable** y **Code Simplification** instaladas para el agente (2027-01-01) y aplicadas en dos rondas:
    - **Skills**: `npx impeccable install --providers=opencode --project` → `.opencode/skills/impeccable/` (+ comando `.opencode/commands/impeccable.md`); `npx skills add addyosmani/agent-skills --skill code-simplification --agent opencode --project --copy` → `.agents/skills/code-simplification/` y `skills-lock.json`. Las reglas permanentes de calidad y anti-redundancia quedaron en `AGENTS.md` §10–11; se retiró la copia antigua duplicada de Impeccable en `skills/` conservando `LICENSE` y `NOTICE.md` junto a la instalación oficial. Ambas skills se cargaron y usaron durante la tarea (auditoría nativa sin DOM/CSS: revisión de código y capturas reales; sin detector web).
    - **Redundancias textuales eliminadas**: descripciones de ayuda de Ajustes («Desactiva las animaciones…», «Reproduce el siguiente episodio…», «Se elige al buscar servidores…», «Si falla, se cambia…», «Saltar el opening con AniSkip.» / «…ending…» / «…resumen inicial…», «Usa la GPU…», «Límite de texturas en RAM…», «Número máximo de imágenes…», «Imágenes descargadas y respuestas guardadas en disco.»); «(AniSkip)» fuera del título de la sección; la sección «Actualizaciones» ya no repite el título en una fila ni explica la verificación SHA-256 (la verificación se conserva en `services/update.rs`); pie de Ajustes sin la línea `mpv … FFmpeg …` (se registra en `koma.log` al iniciar: «motor de vídeo: …»); placeholder de búsqueda «Buscar anime…»; estados vacíos de Mi lista y Explorar sin descripciones redundantes (solo icono, título y acción); «Sin episodios disponibles.» en la ficha; «Volver a la ficha» en el fin del episodio; notas «Sin pistas de audio seleccionables.» / «Sin pistas de subtítulos.» y sin fila «Desactivados» vacía; toast de error de SQLite sin detalle técnico (el detalle va al registro); errores de actualización sin nombres de archivo ni SHA-256; pluralización correcta «1 episodio» al marcar temporadas; tooltips que repetían el botón eliminados (marcar temporada); tooltip de silencio dinámico («Silenciar (M)» / «Activar sonido (M)»).
    - **Interfaz**: modal de Ajustes compacto (filas de 36 px y espaciado compacto, sin descripciones; «Datos» y «Actualizaciones» con título y botón en la misma fila; pie «Koma» + versión y «Listo» centrados); a 1440×900 cabe completo y a 1280×720 conserva cabecera/pie fijos con scroll interno. Estados vacíos recentrados (icono, título y «Explorar catálogo»/«Limpiar búsqueda»); toast con ancho máximo y ajuste de línea; botones primarios y controles sobre vídeo tokenizados en `theme.rs` (`PRIMARY_*`, `MEDIA_SURFACE*`, `MEDIA_CHROME_BUTTON`, `WARM_SHADE`, `TOAST_ERROR_TEXT`).
    - **Código simplificado**: `theme::content_metrics` compartido por Inicio/Explorar/Ficha/Mi lista; `components::select_field` unifica filtros de Explorar y selector de temporada; `Button::show_centered` reemplaza cuatro bloques de botón centrado; `virtualized_grid` y `remove_mylist_item` eliminan la triplicación de Mi lista; `string_filter_options` y `update_completed` eliminan repetición; `toggle_subtitles` unifica tecla C y botón; se centralizó el log del motor de vídeo y el mensaje de error de BD; eliminados código muerto y recursos sin uso (`ByteCache`, `CardEnv::paint_image`, `wide_card_height`, `divider`, `lerp_color`, `play_release`, `prefers_dub`, `is_not_found`, `max_episode`, `failed_servers`, `set_hwdec`, `current_server_label`, `texture_count`, `get_fresh`, `matches_query`, `set_episode_duration`, `save_progress_bulk`, `ButtonKind::{Accent,Danger}`, 18 iconos Lucide sin uso, campos de estado nunca leídos, `AppEvent::SkipTimes.request_id`, campos sin uso de `Release`/`UpdateInfo`, `HomeData.issues` movido al registro, `ui::t`, dependencia `once_cell`).
    - **Producto final**: el instalador incluye ahora `installer/LEEME.md` (guía breve de uso, atajos, actualizaciones y datos) como `LEEME.md`, en lugar del README de desarrollo.
    - **Verificación**: `cargo fmt --check`, `cargo check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (79 superadas, 0 fallidas) y `cargo build --release` correctos. Autopilot `layout` con perfil aislado en el monitor LG a 1440×900 (`shots/koma_audit_before` y `shots/koma_audit_after2`) y 1280×720 (`shots/koma_audit_720`) y `marks` (`shots/koma_audit_marks`, 8 capturas): revisadas Ajustes (completo a 1440×900; scroll con cabecera/pie fijos a 1280×720), Inicio, Explorar (placeholder nuevo), Explorar sin resultados, Mi lista vacía y con tarjeta, Ficha, Reproductor y toast. CI en verde para `v1.1.3` (incluida la compilación del instalador con el nuevo `LEEME.md`) y release publicada. No se repitieron clics reales en cada control del modal ni la instalación/actualización real para 1.1.3; la interacción del modal sigue cubierta por `modal_de_ajustes_permite_toggles_y_desplegables`.

20. **Catálogo multiproveedor y centrado óptico del botón Play (v1.2.0)** — Ampliación del catálogo con agregación real de proveedores, manteniendo una única interfaz:
    - **Botón Play**: `icons::paint` aplica un desplazamiento óptico del 9 % del tamaño hacia la derecha al triángulo de `PLAY` (su masa visual queda a la izquierda de la caja de tinta); el resto de iconos siguen centrando su tinta exactamente. Prueba unitaria `iconos_centrados_opticamente` actualizada y comprobación visual con captura real de hover en la tarjeta de «Últimos episodios» (`icon-profile/data/screenshots/captura-001.png`, recorte 4× `icon-profile/crop_play2.png`).
    - **Cliente Stremio nativo** (`providers/stremio.rs`): manifest, catalog (búsqueda, género y `onair`), meta y stream del addon público AnimES v1.6.2 con `reqwest`/`serde` (sin Node, Stremio ni navegador). Filtra torrents/YouTube/HTML y solo acepta URLs multimedia directas (`mp4`, `m3u8`, `webm`, `mkv`, `mov`), conservando `Referer`/`User-Agent` de `behaviorHints.proxyHeaders`. Reintento único con espera de 350 ms ante fallo de red/timeout; tiempo máximo por petición 12 s.
    - **Proveedores verificados en vivo (2027-01-01)**: TioAnime, Henaojara, Latanime y PorygonSubs (catálogo, ficha y streams); AnimeAV1 sigue siendo nativo y el addon aporta además streams cruzados. Probado: búsqueda `frieren` (AnimeAV1 2 + TioAnime 2 + Henaojara 2 + Latanime 2 + PorygonSubs 0 = 8 entradas → 4 únicas: 2 nativas + 2 Latanime; 4 duplicados TioAnime/Henaojara eliminados); ficha `tioanime:sousou-no-frieren` con 28 episodios, AniList validado (`mal=52991`, banner) y 2 proveedores asociados (TioAnime + Henaojara); 4 fuentes directas (AnimeAV1 YourUpload/MP4Upload SUB/DUB + TioAnime YourUpload); ficha solo externa `latanime:frieren-mas-alla-del-final-del-viaje-latino` con 38 episodios (según el catálogo real de Latanime) y stream directo `Latanime · MP4Upload` DUB latino que reproducido en libmpv a 1920×1080 (`shots/koma_multi_flow/U3_player_external.png`; carga→vídeo listo 4,37 s en el entorno aislado, muestra única no benchmark). **Apotoxin Fansub** solo se anuncia en streams del addon para Detective Conan y la consulta de prueba con `animeav1:detective-conan:1` devolvió 0 streams: no verificada. **JKAnime** (403 al servidor del addon y reproductor JKPlayer con JS/cifrado), **MonosChinos** (scrapers con JS/Cloudflare/CryptoJS) y **AnimeJL** (`animejl.com` 403, embeds anti-bot) no se integraron y quedan documentados como pendientes/incompatibles; no se afirma que funcionen.
    - **Cobertura y fusión**: catálogo inicial de Explorar pasa de 1000 a **1032 títulos** (32 externos únicos en emisión; captura `shots/koma_multi_3/L2_explore.png`); fila «En emisión» de Inicio con 17 entradas, 6 de proveedores externos (`probe homecount`; 240 entradas `onair` consultadas: TioAnime 23, Henaojara 139, Latanime 75, PorygonSubs 3, antes de deduplicar). Búsqueda unificada y filtro de género único consultan los catálogos externos en paralelo con AnimeAV1 y toleran su caída. La ficha descubridora asocia proveedores por título normalizado, año, formato, marca de temporada y número de episodios (nunca mezcla temporadas distintas, películas, OVAs ni remakes) y fusiona episodios faltantes.
    - **Identidad y datos**: `anime_id_map` con 34 294 correspondencias Fribb descargadas y guardadas en 0,34 s (prueba real); `provider_entries` asocia proveedores a la ficha; `server_stats` acumula intentos/éxitos/errores/interrupciones/tiempo hasta primer fotograma/buffering/resoluciones. Migración aditiva v3 con copia de respaldo `koma.db.bak-v2` verificada por prueba unitaria; el progreso de animes solo externos usa un `anime_id` canónico y funciona en Mi lista/Continuar viendo.
    - **Selección y reproducción**: preferencias de idioma/calidad/otro idioma/servidor en Ajustes; ranking por idioma, calidad, servidor preferido y puntuación dinámica 0-100 (fuentes nuevas neutras); estadísticas locales y aviso «Cambiando de servidor…» durante el fallback; `koma.log` registra solo esquema y host de la URL (sin tokens ni query firmada). Reproducción real verificada con stream directo del addon (`.mp4` con `Referer`/`User-Agent` de `proxyHeaders`) y con el flujo nativo.
    - **Verificación**: `cargo fmt --check`, `cargo check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (**102 superadas, 0 fallidas**; incluye parseo real del addon con fixtures propios, rechazo de torrents/HTML, dedupe de catálogo, validación de temporadas/remakes/películas, fusión de episodios, unión de fuentes sin repetir URL, scoring por idioma/calidad/estadísticas, migración v3 con respaldo, estadísticas SQLite, Fribb y búsqueda unificada con proveedor caído) y `cargo build --release` correctos. Autopilot `multi` en perfil aislado y monitor LG (`shots/koma_multi_flow`: ficha externa U2, reproducción externa U3, búsqueda unificada U4) y `layout` (Ajustes completo a 1440×900 en `shots/koma_multi_3/L4_settings.png`). CI en verde y release `v1.2.0` publicada.

### Pruebas no ejecutadas (o no verificables en este entorno)

- **Teclado físico, touchpad y botón de silencio reales**: no se pulsaron teclas físicas ni gestos de touchpad en esta pasada; los atajos del reproductor están implementados y el autopilot ejercita las acciones equivalentes por código. Sí se usó **teclado real inyectado** (`keybd_event`: Ctrl+V, Ctrl+A, Ctrl+C) en el monitor secundario LG para el punto 18 y **ratón real** (clics y rueda inyectados con `mouse_event` sobre el release en el monitor secundario LG) para los puntos 10 y 11. La restauración del audio al subir volumen estando en silencio está implementada en `PlayerSession::set_volume` y revisada por código, pero no se comprobó con audio audible (el autopilot se ejecuta silenciado).
- **Menú de configuración del reproductor con clics reales** (velocidad, pista de audio, subtítulos, servidor): verificado visualmente que se abre por encima de su botón, sin clic real sobre cada opción en esta pasada.
- **Firma con un certificado de CA de confianza y aviso de SmartScreen**: no se dispone de un certificado OV/EV; no se ha podido comprobar que Windows deje de mostrar el aviso. Con un certificado autofirmado la firma es válida pero SmartScreen sigue avisando. Configurando los secretos `WINDOWS_CERT_PFX_BASE64` y `WINDOWS_CERT_PASSWORD` en GitHub, el workflow firma `Koma.exe` y el instalador sin tocar código.
- **Asistente gráfico del instalador y desinstalador**: solo se ejecutó la instalación silenciosa; no se recorrió el asistente visual ni se ejecutó `unins000.exe`.
- **Actualización automática sobre el perfil real**: la prueba completa 1.0.0 → 1.0.2 se hizo con un perfil aislado; en el perfil real se instaló 1.0.0, se migraron los datos y se relanzó la versión 1.0.2 ya instalada.
- **Reproducción de un episodio completo en tiempo real** (24–26 min): no realizada; el EOF real se verificó saltando cerca del final con `MPV_EVENT_END_FILE` en los episodios 1 y 2.
- **Pantalla 4K nativa (3840×2160)**: el entorno dispone de 2560×1440 y 1920×1080; el caso 4K al 200 % (1280×720 lógicos) se cubrió con zoom 2.0 sobre 2560×1440.
- **Ventana lógica 2560×1440 a 1:1**: Windows limitó la ventana a 1920×1009 al pedirla en este monitor; se validó 2400×1300 a 1:1 y 2048×1152 lógicos con zoom 1.25.
- **HLS (Zilla) como fuente reproducible**: en este entorno los segmentos responden 403 de Cloudflare sin navegador, por lo que la sonda lo descarta correctamente; no se reprodujo vídeo HLS.
- **Otros servidores y audio doblado**: la reproducción verificada usó MP4Upload SUB; YourUpload, HLS y DUB se listan como candidatos y comparten el mismo flujo de resolución, pero no se reprodujeron en esta pasada.
- **Subtítulos ASS/SSA/SRT y pistas múltiples de audio**: el episodio verificado no incluía pistas de subtítulos; el menú muestra «Sin pistas de subtítulos.» y la selección de pistas está implementada sobre propiedades de mpv, sin prueba con un archivo que las contenga.
- **Pausa real de la cuenta atrás al pausar el vídeo**: la lógica usa la posición real de reproducción (que se detiene al pausar), pero no se añadió un paso específico que pause durante los últimos 15 s y capture la tarjeta congelada.
- **Interacción real del modal de Ajustes rediseñado (1.1.3)**: se verificó visualmente en capturas a 1440×900 y 1280×720 y con la prueba unitaria de capas/interactividad; no se repitió con ratón real el clic en cada interruptor/desplegable del modal compacto.
- **Rutas de error nuevas (1.1.3)**: los toasts de error de SQLite/actualizador con texto simplificado y el ajuste de línea de títulos largos en toasts están implementados y compilados, pero no se provocaron fallos reales para capturarlos.
- **Instalador 1.1.3 con `LEEME.md` nuevo**: CI compila y empaqueta el instalador con `installer/LEEME.md`; no se reinstaló en local para abrir el `LEEME.md` resultante.
- **Proveedores no integrados (1.2.0)**: JKAnime, MonosChinos y AnimeJL no se integraron (requieren JS/Cloudflare/JKPlayer o devuelven 403); Apotoxin Fansub no se verificó como fuente independiente. El catálogo externo depende de la disponibilidad del addon público AnimES; si cae, Koma sigue funcionando con AnimeAV1.
- **Resultados progresivos (1.2.0)**: las consultas externas se lanzan en paralelo con timeout de 12 s y se fusionan al completarse; no se pintan resultados parciales proveedor a proveedor. La intersección de filtros complejos (género + año + estado + tipo + orden) solo se aplica al catálogo nativo; los catálogos externos se usan en búsqueda por texto, catálogo inicial, género único y fila «En emisión».
- **Estadísticas y fallback reales (1.2.0)**: las estadísticas por servidor y el aviso «Cambiando de servidor…» están implementados y cubiertos por pruebas unitarias y compilación; no se provocó un fallo real de servidor en mitad de un episodio para capturar el cambio de servidor conservando la posición. El impacto en RAM/CPU y la cobertura completa de todos los proveedores no se midieron con una metodología estable (solo muestras puntuales de tiempo de carga).
- **Animes solo externos sin `malId`**: la validación AniList por título funciona cuando el título coincide (p. ej. TioAnime/Henaojara); catálogos con títulos traducidos distintos (Latanime) pueden quedar sin `malId` y por tanto sin AniSkip, aunque sí tienen ficha, fuentes y progreso.

## Limitaciones conocidas

- El catálogo sin filtros de AnimeAV1 está limitado a 1000 resultados / 50 páginas; la paginación se detiene en ese límite.
- HLS (Zilla) y los embeds que exigen JavaScript/anti-bot pueden no estar disponibles según el servidor; el reproductor cambia de servidor automáticamente y muestra el selector cuando hay más de una fuente real.
- La reproducción depende de que los proveedores externos sigan operativos; no hay catálogo local.
- Solo Windows x64 (la carga de `libmpv-2.dll` y el escalado DPI usan APIs de Windows).

## Licencias de terceros

- **Manrope**, **Inter** y **Noto Sans JP**: SIL Open Font License 1.1 (`assets/fonts/*-OFL.txt`).
- **Lucide Icons**: ISC (`assets/icons/Lucide-LICENSE.txt`).
- **libmpv / mpv** (`vendor/mpv/libmpv-2.dll`): mpv es GPLv2+ (la DLL distribuida por el proyecto mpv se ofrece bajo GPLv2+ / LGPLv2.1+ según build); consulte la licencia de mpv antes de redistribuir.
- Resto de dependencias Rust: ver `Cargo.lock` y sus licencias en crates.io.
