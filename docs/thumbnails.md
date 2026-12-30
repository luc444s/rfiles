# Miniaturas nativas (`rthumb`)

Estado: **implementado** en `rfiles` sobre `rGUI` (`rgui-draw`).
La funcionalidad está **desactivada por defecto**. No hay Tokio, daemons,
runtimes externos ni polling periódico.

## 1. Modos de calidad

Se seleccionan en **Settings → Thumbnails** o en
`$XDG_CONFIG_HOME/rfiles/thumbnails.conf` (por defecto
`~/.config/rfiles/thumbnails.conf`):

```ini
quality=Disabled
disk_cache=0
disk_cache_mb=64
```

| Modo | Resolución máx. | Formato | Caché RAM | Memoria temporal de decodificación | Filtro de escalado |
|---|---:|---|---:|---:|---|
| Disabled | — | — | 0 | 0 | — |
| Economy | 32×32 | RGB565 | 1 MiB | 4 MiB | nearest |
| Balanced | 128×128 | RGB565 | 4 MiB | 12 MiB | bilineal |
| High Quality | 256×256 | RGBA8888 | 16 MiB | 24 MiB | bilineal |

La relación de aspecto se conserva siempre; no se recorta ni se deforma y no
se amplían las fuentes pequeñas al generar la miniatura. En RGB565 la
transparencia se compone sobre blanco; en RGBA8888 se conserva el canal alpha.
Con `Disabled` no se crea ningún worker, no se asigna caché y se dibujan los
iconos normales. El modal guarda las preferencias de forma atómica con el
mismo patrón de fichero temporal + `rename` que el resto de preferencias.

### Vista rápida (`Espacio` + clic)

Mantener `Espacio` y hacer clic en una imagen abre una vista rápida centrada;
la resolución máxima de decodificación sigue el modo de miniaturas:

| Modo | Resolución máxima de la vista rápida |
|---|---:|
| Disabled | 480 px |
| Economy | 480 px |
| Balanced | 720 px |
| High Quality | 1080 px |

La vista rápida usa un scheduler de un solo trabajo y el mismo decoder acotado
de `rthumb`; funciona también con las miniaturas de cuadrícula desactivadas.
Mantener `Espacio` + clic en cualquier archivo que no sea una imagen soportada
muestra una vista rápida: los archivos de texto/código (`.toml`, `.rs`, `.py`,
`.go`, `.md`, etc.) se muestran como texto con encabezados Markdown cuando
aplica, y los binarios muestran un volcado hexadecimal acotado. El contenido
de texto/código y el volcado hexadecimal usan DejaVu Sans Mono. La lectura es
acotada en un worker y admite scroll. Al soltar `Espacio`, con `Esc` o con un
clic se cierra.

## 2. Arquitectura

```
src/rthumb/
    config.rs    modos, límites, carga/guardado persistente
    format.rs    PixelFormat, Thumbnail, fit de aspecto, orientación EXIF, RGB565
    cache.rs     ThumbKey, caché LRU por bytes y caché persistente opcional
    decoder.rs   JPEG/PNG/WebP/BMP/GIF con límites y presupuesto temporal
    worker.rs    único worker bajo demanda, cola acotada y priorizada
    mod.rs       ThumbnailManager, estados, métricas y preloading de viewport
src/thumbnail_ui.rs   integración rfiles (viewport, teclado/scroll, repintado)
```

`rthumb` no conoce `Files` ni la interfaz. `rGUI` no contiene lógica de
gestores de archivos: `rgui-draw` solo aporta primitivas de imagen.

### Carga asíncrona

- Un único worker (`rthumb`) creado cuando hay solicitudes y terminado cuando
  la cola queda vacía. Un solo hilo de trabajo como máximo; nunca uno por
  imagen.
- Cola acotada a **32 solicitudes** (incluyendo el trabajo activo), ordenada
  por prioridad de distancia al centro del viewport; la región de precarga
  tiene prioridad inferior a lo visible.
- El worker notifica al hilo gráfico por el `UnixStream` de wake existente
  (`wake_writer`), drenado por `run_state`. El extremo del worker es
  non-blocking para que una interfaz ocupada nunca bloquee al worker.
- No hay temporizadores periódicos, daemons ni `poll` en reposo.
- Cada cambio estructural (directorio, pestaña, zoom, modo de vista, cambio de
  calidad, resize o desactivación) incrementa un **generation id**, cancela
  cola/trabajo activo y descarta resultados de generaciones anteriores.
- Al salir del viewport se eliminan las solicitudes pendientes y se marca
  cancelado el trabajo activo; una cancelación cooperativa se comprueba antes
  de decodificar, entre filas del PNG y antes de publicar el resultado.

### Lazy loading y estados

Solo se planifican las celdas visibles de la cuadrícula más **una fila de
precarga** arriba y abajo (`prefetch_range`). Nunca se recorren las 30.000 o
100.000 entradas de un directorio para pedir miniaturas. En vista Lista no se
generan miniaturas; los resultados de búsqueda recursiva permanecen ligeros.

```rust
pub enum ThumbnailState {
    Pending,
    Loading,
    Ready,
    Failed,
    Unsupported,
    Cancelled,
}
```

Mientras no hay miniatura lista (Pending/Loading/Failed/Unsupported/Cancelled
o mientras el archivo no está en el viewport) se dibuja el icono normal. No se
añaden spinners ni animaciones. Los fallos se registran temporalmente en una
tabla acotada (4096 entradas) para no reintentar indefinidamente; se limpian
al recargar el directorio (botón refresh / `F5` / navegación) o al cambiar de
modo. Un archivo modificado cambia su clave por identidad/mtime y se vuelve a
intentar al recargar.

## 3. Decodificación segura

Se investigaron y usan decoders Rust existentes en lugar de implementar
formatos desde cero:

- **JPEG**: `zune-jpeg` con decodificación reducida por IDCT (`Eighth`,
  `Quarter`, `ThreeEighths`, `Half`, `FiveEighths`, `ThreeQuarters`,
  `SevenEighths`) eligiendo la reducción más agresiva que todavía cubra el
  tamaño destino. Una foto de 48 MP no se decodifica completa a RGBA cuando
  basta una miniatura de 32/128/256 px. Soporta JPEG baseline/progresivo;
  lossless cae a decodificación completa si cabe en el límite.
- **PNG**: `png` en streaming fila a fila con un downsampler por cajas cuando
  no es entrelazado; el pico temporal es una fila más acumuladores pequeños,
  no la imagen completa. PNG entrelazado u orientación no normal se decodifica
  en buffer completo solo si cabe en el presupuesto temporal.
- **BMP**, **GIF** (únicamente primer frame) y **WebP** (primer frame):
  decoders de `image`/`image-webp`, con límites de dimensiones, píxeles y
  memoria de salida; si no caben en el presupuesto se usa el icono genérico.
- Detección por magic bytes, nunca por extensión únicamente. Extensiones
  soportadas para encolar: `jpg`, `jpeg`, `jpe`, `jfif`, `png`, `webp`, `bmp`,
  `gif`. AVIF, HEIF, RAW y vídeo quedan fuera de esta fase.
- Límites: entrada comprimida ≤ 64 MiB; dimensión máxima 16.384 px; 64
  millones de píxeles fuente; presupuesto temporal por modo según la tabla;
  todas las multiplicaciones usan `checked_*`.
- Se abre el archivo con `O_NONBLOCK`, se exige que sea un fichero regular
  (se rechazan FIFOs/dispositivos sin bloquear), se verifica `dev/ino/size/
  mtime` antes de decodificar y después de decodificar. Si el archivo cambia,
  se elimina o se sustituye durante el proceso, el resultado se descarta.
- Orientación EXIF aplicada en el remuestreo para JPEG, PNG/WebP con eXIf.
- No se ejecuta contenido activo del archivo; no se escriben originales.
- No hay un timeout falso: `DECODE_SOFT_DEADLINE` (15 s) solo se comprueba de
  forma cooperativa al terminar; una lectura bloqueada en un montaje remoto o
  una llamada interna no interrumpible del decoder solo puede ignorarse al
  volver. El hilo de interfaz nunca espera esa llamada.

## 4. Memoria y cachés

### Caché RAM

`ThumbCache` es una LRU limitada por **bytes contabilizados**, no por número
de entradas. Cada entrada contabiliza capacidad real del buffer de píxeles,
cabecera de `Thumbnail`, bytes crudos de ruta/clave, struct de clave y coste
estimado de índice/entrada. La inserción evicta la entrada menos usada hasta
respetar el presupuesto; una miniatura mayor que el presupuesto completo se
rechaza. Al cambiar el presupuesto se evicta y se reduce capacidad sobrante;
al desactivar se libera el vector y el índice (`clear_and_shrink`). El
renderer consulta la caché por préstamo (`&Thumbnail`): no se duplica píxel
entre worker, cola, caché, pestaña y renderer. El resultado del worker se mueve
a la caché; los resultados obsoletos se eliminan al drenar el canal.

La memoria temporal de decodificación se mide aparte (`temp_max` en las
métricas y en `--trace`), con presupuesto propio por modo.

### Caché persistente opcional

Desactivada por defecto (`disk_cache=0`). Tamaño configurable (8 MiB–4096 MiB,
por defecto 64 MiB) desde Settings o el fichero de configuración. Se escribe
en `$XDG_CACHE_HOME/rfiles/thumbnails/<2 hex>/<hash>.rtn` con cabecera y
píxeles binarios del modo exacto.

- Clave persistente = bytes crudos de la ruta original (sin `to_string_lossy`),
  `dev`, `ino`, tamaño, mtime (s + ns), resolución máxima y formato. Cambiar
  el archivo o el modo invalida la entrada; nunca se modifican los originales.
- Todo el I/O de disco ocurre en el worker, nunca en el hilo de interfaz.
- Seguridad: se crean y verifican componentes bajo `XDG_CACHE_HOME` sin
  seguir symlinks; se rechaza un directorio o archivo symlink; el archivo
  temporal se crea con `O_CREAT|O_EXCL|O_NOFOLLOW` y se publica con `rename`
  atómico; la lectura usa `O_NOFOLLOW` y valida cabecera/tamaño/formato.
- Presupuesto en disco: se escanea bajo demanda y se eliminan los ficheros más
  antiguos antes de superar el máximo configurado.

**Evaluación FreeDesktop**: el estándar de miniaturas de FreeDesktop usa PNG
en `~/.cache/thumbnails/{normal,large,x-large}` con nombres derivados de un
hash de la URI `file://`, tamaños máximos 128/256/512 y metadatos PNG. Se
evaluó compartir esa caché, pero no se adoptó como almacenamiento principal
en esta fase porque: (1) no cubre la resolución exacta 32×32 de Economy; (2)
obligaría a codificar PNG y una dependencia de encoder para cada escritura;
(3) mezclar entradas RGB565/RGBA8888 con consumidores externos requiere
renegociar formato y podría interferir con otras aplicaciones; (4) el
presupuesto y la invalidación por `dev/ino/mtime` son más precisos en una
caché propia. La integración futura podría añadir un backend FDO de solo
lectura/escritura PNG separado sin cambiar las claves ni el worker.

## 5. Integración con rGUI y rfiles

`rgui-draw` añade primitivas mínimas y sin dependencias nuevas:

- `PixelFormat::Rgb565` y `PixelFormat::Rgba8888`.
- `ImageView<'a>` sobre memoria prestada (datos, ancho, alto, formato).
- `Canvas::draw_image(ImageView, Rect, ScaleFilter)` con `Nearest` y
  `Bilinear`, clipping al rectángulo actual y alpha blending en formato
  straight-alpha (premultiplicado durante la interpolación para evitar halos).
- RGB565 se convierte directamente al framebuffer ARGB8888 durante el
  renderizado; no se crea un buffer RGBA completo por miniatura.
- Se escribe directamente sobre el buffer SHM existente: sin superficies
  Wayland nuevas, sin framebuffers intermedios, sin GPU y sin romper la
  liberación de buffers SHM en reposo.
- `render_hybrid` admite repintado parcial de paneles personalizados: cuando
  llega una miniatura lista, se marca solo la celda y se rasteriza/damagea la
  unión de rectángulos sucios dentro del panel de lista, reutilizando el
  buffer si sigue vivo; tras la liberación por inactividad se repinta completo
  bajo demanda.

En rfiles las miniaturas se muestran únicamente en cuadrícula:
aspecto original centrado dentro del icono de zoom actual, selección
rectangular, drag and drop, táctil y todos los temas se mantienen; Lista y
búsqueda recursiva no generan miniaturas. Al desactivar se restauran
inmediatamente los iconos y se liberan caché/estados/cola; el trabajo activo
cooperativo termina en el worker al volver el decoder y se descarta.

## 6. Pruebas automatizadas

`cargo test --release` incluye pruebas de:

- configuración/roundtrip persistente y clamps; valores por defecto (`Disabled`);
- LRU por bytes, presupuesto, rechazo de entradas grandes, reducción y limpieza;
- claves con ruta no UTF-8, identidad, tamaño, mtime, calidad y formato;
- caché de disco: roundtrip, corrupción, límite de tamaño, symlinks rechazados;
- decodificación de JPEG, JPEG con EXIF 6, PNG con alpha, PNG grande en
  streaming, BMP, GIF animado (solo primer frame), WebP; los tres modos;
- JPEG con decodificación reducida y pico temporal acotado; PNG grande con
  pico temporal independiente de la imagen completa;
- corrupción, bombas de descompresión, formatos no soportados, cancelación,
  archivos modificados/eliminados y rechazo de directorios;
- worker perezoso, cola ≤32, prioridad, salida al vaciar la cola, sin hilos
  acumulados; invalidación por generación, cambios de modo, activar/desactivar
  100 veces, fallos sin reintentos infinitos y reintento explícito;
- estrés de scroll/tab/zoom/modo con 400 pasos y ventana final estable;
- geometría de `prefetch_range` sobre 100.000 entradas (solo ventana + 1 fila).

## 7. Pruebas de estrés y benchmarks reales

Host: Linux 6.6.118-4k AArch64, Rust 1.100.1, Wayland, salida 2×. Binario
release. El script `benchmarks/thumbnails.py` genera datasets de 100, 1.000,
10.000, 30.000 y 100.000 entradas (symlinks a fixtures reales JPEG/PNG/BMP/GIF/
WebP; se escanean todos los nombres) y mide el proceso real con
`/proc/$pid/smaps_rollup`, `/proc/$pid/status`, `/proc/$pid/stat` y ficheros en
`/proc/$pid/fd`.

```sh
python3 benchmarks/thumbnails.py --generate /tmp/rfiles-thumb-bench --sizes 100,1000,10000,30000,100000
python3 benchmarks/thumbnails.py --dataset /tmp/rfiles-thumb-bench/1000 --modes Economy --geometry 600x920
python3 benchmarks/thumbnails.py --dataset /tmp/rfiles-thumb-bench/1000 --modes Economy --disk-cache
cargo run --release --example thumb_decode_bench
```

### Comparativa de modos (misma geometría: lista 600×920, escala 2×, 1.000 archivos)

Valores reales de una ejecución limpia; RSS/PSS/PSS_Anon/PSS_Shmem en KiB,
memoria en reposo tras 2,5 s sin actividad y liberación de SHM (`--trace`):

| Métrica | Disabled | Economy | Balanced | High Quality |
|---|---:|---:|---:|---:|
| RSS reposo | 2.364 | 3.456 | 4.100 | 8.612 |
| PSS reposo | 1.659 | 2.751 | 3.395 | 7.907 |
| PSS_Anon | 512 | 1.088 | 1.720 | 6.216 |
| PSS_Shmem | 0 | 0 | 0 | 0 |
| VmHWM (pico activo) | 14.928 | 16.020 | 16.656 | 20.296 |
| Caché RAM real | 0 | 104.250 B | 647.010 B | 5.188.820 B |
| Presupuesto RAM | 0 | 1 MiB | 4 MiB | 16 MiB |
| Entradas en caché | 0 | 72 | 72 | 90* |
| Pico temporal decoder | 0 | 118.203 B | 133.563 B | 250.206 B |
| Hilos (reposo / pico) | 1 / 1 | 1 / 2 | 1 / 2 | 1 / 2 |
| Descriptores abiertos | 9 | 9 | 9 | 9 |
| Ticks CPU en 3 s de reposo | 0 | 0 | 0 | 0 |
| Primera miniatura (ms) | — | 16,7 | 18,2 | 32,0 |
| Worker starts/exits | 0/0 | 2/2 | 2/2 | 3/3 |

\* La ejecución de High Quality vio un cambio transitorio de geometría del
compositor durante el arranque y decodificó 90 claves antes de estabilizar;
la caché quedó muy por debajo del presupuesto de 16 MiB. En el resto de
ejecuciones limpias fueron 72 entradas. El script fija `RFILES_SCALE=2` y
reintenta hasta que la geometría final medida en `--trace` coincide.

Con miniaturas desactivadas no se asigna caché, no se lanza worker y no se
crean hilos: las únicas diferencias frente a la versión original son las
páginas de código del binario de decoders (`PSS_File`), porque la aplicación
sigue siendo 1 hilo, 0 SHM en reposo y 0 ticks de CPU.

### Estrés por tamaño de directorio (Economy; misma geometría)

| Entradas | Modo | RSS reposo KiB | PSS_Anon KiB | Entradas miniatura | Caché miniatura | Hilos reposo | Fds | Worker starts/exits |
|---:|---|---:|---:|---:|---:|---:|---:|---|
| 100 | Disabled | 2.168 | 308 | 0 | 0 | 1 | 9 | 0/0 |
| 100 | Economy | 3.320 | 944 | 72 | 104.178 B | 1 | 9 | 2/2 |
| 1.000 | Disabled | 2.372 | 516 | 0 | 0 | 1 | 9 | 0/0 |
| 1.000 | Economy | 3.476 | 1.104 | 72 | 104.250 B | 1 | 9 | 2/2 |
| 10.000 | Disabled | 3.572 | 1.712 | 0 | 0 | 1 | 9 | 0/0 |
| 10.000 | Economy | 4.696 | 2.320 | 72 | 104.322 B | 1 | 9 | 2/1* |
| 30.000 | Disabled | 6.380 | 4.528 | 0 | 0 | 1 | 9 | 0/0 |
| 30.000 | Economy | 7.552 | 5.184 | 72 | 104.322 B | 1 | 9 | 1/1 |
| 100.000 | Disabled | 16.236 | 14.384 | 0 | 0 | 1 | 9 | 0/0 |
| 100.000 | Economy | 17.428 | 15.060 | 72 | 104.394 B | 1 | 9 | 1/1 |

\* El hilo terminó (1 hilo final) y se recogió en el siguiente evento; el
contador de `worker_exits` refleja solo `join` ya ejecutados. El crecimiento
de RSS/PSS_Anon con el tamaño del directorio es el vector de entradas del
listado (`Entries`), idéntico en Disabled y Economy; la caché de miniaturas,
el número de miniaturas generadas (72 visibles/precarga) y los hilos no crecen
con el tamaño de la carpeta. No se decodificaron 10.000/30.000/100.000
archivos.

### Caché persistente real

Con `disk_cache=1` en un directorio de 100 imágenes: primera ejecución creó
72 ficheros (`81 KiB` con presupuesto 16 MiB); segunda ejecución con la misma
caché: `decoded=0`, `disk_hits=105`, `temp_max=0`, `cache_entries=72`. No se
modificó ningún original.

### Decodificación por formato y modo (`thumb_decode_bench`, µs)

| Formato | Economy p50 | Balanced p50 | High p50 | Pico temporal Economy/Balanced/High (B) |
|---|---:|---:|---:|---|
| JPEG 320×160 escalado | 38 | 142 | 634 | 4.958 / 56.318 / 250.206 |
| JPEG EXIF 6 escalado (HQ sin escala) | 38 | 142 | 490 | 7.866 / 51.576 / 203.042 |
| PNG 64×32 alpha | 22 | 36 | 45 | 1.176 / 4.248 / 8.344 |
| PNG 1200×600 streaming | 4.021 | 4.418 | 5.803 | 118.203 / 133.563 / 248.251 |
| BMP 40×20 | 10 | 13 | 15 | 5.878 / 6.454 / 8.054 |
| GIF primer frame 30×30 | 15 | 15 | 19 | 5.599 / 5.599 / 7.399 |
| WebP 50×25 | 12 | 21 | 27 | 4.826 / 6.302 / 8.802 |

El coste temporal incluye apertura/verificación de identidad, lectura y
decodificación; el pico temporal es el cargo máximo contabilizado (entrada +
buffers intermedios + salida durante la construcción), nunca superior al
presupuesto del modo.

### Latencia de interacción (proxy CPU release, 24 celdas 168×168 px, escala 2×)

| Modo | p50 µs | p95 µs | p99 µs | Filtro |
|---|---:|---:|---:|---|
| Economy | 2.663 | 2.705 | 2.739 | nearest |
| Balanced | 9.123 | 9.316 | 9.428 | bilineal |
| High Quality | 8.422 | 8.524 | 8.584 | bilineal |

Es el repintado CPU de 24 celdas visibles; un repintado parcial de una sola
celda al completarse una miniatura es del orden de 1/24 de esos valores
(~0,11 ms Economy, ~0,38 ms Balanced/High en este host). El scroll rápido
dibuja iconos en el primer frame y procesa como máximo la cola acotada.

### Dependencias añadidas y coste

Dependencias directas nuevas en `rfiles/Cargo.toml` (todas CPU-only, sin
runtimes externos):

| Crate | Versión resuelta | Uso | Licencia |
|---|---|---|---|
| `image` (features `jpeg,png,webp,bmp,gif`, sin `default-features`) | 0.25.10 | BMP/GIF/WebP y tipos de color | MIT/Apache-2.0 |
| `zune-jpeg` | 0.5.19 | JPEG con IDCT reducida | MIT/Apache-2.0/Zlib |
| `zune-core` | 0.5.6 | opciones/color de zune | MIT/Apache-2.0/Zlib |
| `png` | 0.18.1 | PNG en streaming | MIT/Apache-2.0 |

Transitivas principales (ninguna nueva dependencia para `rGUI`): `gif 0.14.2`,
`image-webp 0.2.5`, `color_quant 1.1.0`, `byteorder-lite 0.1.0`, `bytemuck
1.25.2`, `moxcms 0.8.2`, `pxfm 0.2.4`, `quick-error 2.0.1`, `fdeflate 0.3.7`,
`flate2 1.11.11` + `miniz_oxide 0.8.9/0.9.1`, `simd-adler32 0.3.10`, `adler2
0.2.1`, `crc32fast 1.5.6`, `weezl 0.1.12`, `num-traits 0.2.19`. No se añaden
crates de async, GPU, PNG encoder ni enlazado dinámico adicional.

Coste medido en el binario release (`aarch64-unknown-linux-gnu`, `opt-level`
release, LTO/strip de rfiles): antes **2.636.576 bytes** (~2,52 MiB) según
README; después **4.105.872 bytes** (~3,92 MiB) → **+1.469.296 bytes (~1,37
MiB, +55,7%)**, prácticamente todo páginas de código de decoders mapeadas como
`PSS_File` incluso con miniaturas desactivadas. No hay coste en tiempo de
ejecución con `Disabled`: 0 hilos extra, 0 caché, 0 ticks en reposo.

## 8. Limitaciones conocidas

- Formatos: solo JPEG, PNG, WebP, BMP y GIF (primer frame). AVIF/HEIF/RAW,
  vídeo, SVG y animaciones completas no se decodifican.
- GIF/WebP animados muestran el primer frame (sin reproducción).
- No se aplica gestión de color ICC; se respetan orientación EXIF y alpha.
- PNG entrelazado u orientación no normal requiere buffer completo y puede
  rechazarse si supera el presupuesto temporal; JPEG sin IDCT reducible
  (lossless) también.
- El timeout de 15 s es cooperativo y posterior a la llamada del decoder; no
  interrumpe una lectura bloqueada en un montaje lento ni una llamada interna
  del decoder. La UI sigue respondiendo porque todo ocurre en el worker.
- Al desactivar, un trabajo activo no interrumpible puede tardar en retornar;
  su resultado se descarta por generación/cancelación y la caché/estados se
  liberan de inmediato.
- La caché de disco no es el formato PNG de FreeDesktop; ver evaluación arriba.
- La invalidación por modificación de un archivo en disco se materializa al
  recargar el directorio o cuando cambia la clave por nueva entrada; no se usa
  inotify ni polling para respetar la filosofía sin daemons.
- Los fallos se recuerdan durante la sesión hasta recargar/limpiar; no se
  persisten fallos en disco.
- Las métricas de reposo dependen de la geometría elegida por el compositor y
  de la escala de salida; comparar siempre a igualdad de ambas.
