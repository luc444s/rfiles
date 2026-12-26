# Auditoría de memoria gráfica de rGUI / rfiles (2026-12-26)

Host de prueba: Debian 13, Linux 6.6.118-4k, AArch64, Rust 1.100.1,
GNOME Shell Wayland, salida 3200×2136 con escala física 2×. Todos los valores
de proceso se obtuvieron de `/proc/$pid/smaps_rollup`, `/proc/$pid/status`,
`/proc/$pid/maps` y `/proc/$pid/fd`; los buffers individuales se comprobaron
con `RGUI_DIAGNOSTICS=1` y con `strace` sobre `memfd_create`, `ftruncate` y
`mmap`.

## 1. Diagnóstico de la causa raíz (6 MiB → 12 MiB de PSS_Shmem)

No había una fuga de buffers. La diferencia era de **geometría de ventana**:

| Ventana lógica (escala 2×) | Físico de los 4 planos | Bytes ARGB8888 teóricos | Mapeado real | PSS_Shmem |
|---|---:|---:|---:|---:|
| 788×1020 | 1576×2040 | 12.860.160 B (12.558 KiB) | 12.568 KiB | ~6.284 KiB |
| 1584×1020 | 3168×2040 | 25.850.880 B (25.245 KiB) | 25.256 KiB | 12.628 KiB |

La segunda geometría es la ventana maximizada/ancha de la misma sesión GNOME:
el área es 2,01× la primera y los cuatro buffers SHM crecen proporcionalmente
(`stride * altura_física * 4`, `stride = ancho_físico * 4`, formato
`wl_shm::Format::Argb8888`). `Pss_Shmem` es aproximadamente la mitad de lo
mapeado porque el compositor también mapea los mismos `memfd`; no se duplicó
el número de slots. Con `set_single_buffer(true)` cada plano tiene exactamente
un `wl_buffer`:

| Plano (1584×1020, escala 2×) | Lógico | Físico | Stride | Bytes | Estado en reposo antes |
|---|---:|---:|---:|---:|---|
| `panel-0` (barra superior) | 1584×44 | 3168×88 | 12.672 | 1.115.136 | busy=false tras release |
| `panel-1` (sidebar) | 188×952 | 376×1904 | 1.504 | 2.863.616 | busy=false tras release |
| `panel-2` (lista) | 1396×952 | 2792×1904 | 11.168 | 21.263.872 | busy=false tras release |
| `panel-3` (estado) | 1584×24 | 3168×48 | 12.672 | 608.256 | busy=false tras release |

Total: 4 buffers SHM + 1 buffer single-pixel raíz, 0 pools vivos (el
`wl_shm_pool` se destruye justo tras crear el `wl_buffer`), 0 `wl_buffer`
duplicados, 0 `mmap` huérfanos. Los eventos `wl_buffer.release` se procesan y
marcan el slot como reutilizable; la capacidad reservada coincidía con la
memoria residente porque el pintor llenaba todo el búfer.

Si se desactiva `set_single_buffer(true)` o una aplicación no lo activa, el
renderer puede llegar a retener hasta 4 slots por plano (segundo búfer bajo
demanda tras dos commits seguidos antes del release). Eso explicaría un
2× adicional a igualdad de geometría, pero `rfiles` ya tenía single buffering.
La comparación 6 vs 12 MiB se explica únicamente por el área de ventana.

## 2. Optimizaciones aplicadas

### rGUI (`rgui-wayland`)

- Nueva política opt-in `App::set_release_idle_buffers(Some(delay))`.
  En `run_state`, un `deadline` único integrado en el `poll` existente libera
  los slots SHM que ya recibieron `wl_buffer.release` tras el periodo de
  inactividad. No hay temporizador periódico: tras el único disparo el proceso
  vuelve a bloquearse en `poll` sin timeout.
- `release_idle_buffers()` solo destruye un plano completo si **todos** sus
  slots están libres (`!busy`). Así no se desplazan índices de slots ni se
  confunden eventos `release` pendientes. Destruye el `wl_buffer` y deja caer
  el `MmapMut`/`memfd`; el compositor ya no lee esas páginas según el
  protocolo. No se modifica ningún búfer que el compositor siga usando.
- La recreación es **bajo demanda y por plano**: el siguiente
  `request_repaint` solo recrea y pinta los planos cuya región quedó sucia;
  los demás siguen mostrándose desde la copia del compositor. El primer frame
  tras reposo repinta ese plano completo (no se reutiliza memoria con basura).
- `print_render_diagnostics` ahora informa de `stride`, formato, bytes,
  `busy`, `initialized`, propietario y `release_queued` por búfer.
- Se mantienen: single buffering (`set_single_buffer(true)`), pools
  destruidos tras crear el buffer, `wl_buffer.release` obligatorio antes de
  reutilizar, reutilización de pools/buffers mientras están activos, daño
  parcial por regiones sucias, superficies single-pixel para fondos uniformes
  y ausencia de framebuffers intermedios.

### rfiles

- Activa `app.set_release_idle_buffers(Some(Duration::from_millis(1000)))`.
  Un segundo tras el último frame, los búfers SHM ociosos se liberan; el
  siguiente evento recrea solo los paneles afectados.
- Los workers de búsqueda usan una pila compacta de 512 KiB
  (`thread::Builder::stack_size`), suficiente porque el escaneo y el matcher
  son iterativos, y evitan retener la pila por defecto.
- Al cerrar la búsqueda se libera el estado del corpus/matcher y, solo en
  `close_search`, se llama a `malloc_trim(0)` en glibc para devolver páginas
  libres de arenas del trabajador (no se introduce un allocator nuevo ni se
  hace `shrink_to_fit` indiscriminado).

## 3. Comparativa antes / después

Misma ventana 1584×1020 lógica, escala 2×, reposo 2 s (binario de producción
en disco, sin `RGUI_DIAGNOSTICS`):

| Métrica | Antes | Después | Diferencia |
|---|---:|---:|---:|
| RSS | 27.056 KiB | 1.852 KiB | −25.204 KiB |
| PSS | 13.794 KiB | 1.218 KiB | −12.576 KiB |
| PSS_Anon | 228 KiB | 276 KiB | +48 KiB |
| PSS_File | 938 KiB | 942 KiB | +4 KiB |
| PSS_Shmem | 12.628 KiB | 0 KiB | −12.628 KiB |
| VmHWM | 27.056 KiB | 26.820 KiB | −236 KiB |
| Mappings `/proc/pid/maps` | 30 | 26 | −4 |
| Descriptores abiertos | 8 | 8 | 0 |
| Buffers gráficos vivos | 4 SHM + 1 px | 1 px | −4 SHM |
| Hilos | 1 | 1 | 0 |
| CPU en reposo 5 s | 0–1 ticks | 0 ticks | ≈0 |
| Cambios de contexto en reposo 5 s | ~22 acumulados | ~30 acumulados | 0 durante la ventana |

Escala 1×, misma ventana: PSS 4.298 → 1.198 KiB, PSS_Shmem 3.160 → 0 KiB
(−3.048 KiB de PSS). El pico `VmHWM` activo no aumenta (7.752 vs 7.752 KiB
aproximadamente en escala 1×; 26.820 vs 27.056 KiB en escala 2×).

En reposo de 60 s adicionales con el binario final: RSS/PSS/maps/fds/hilos
constantes, `PSS_Shmem=0`, `cpu_delta=0`, `ctxt_delta=0`.

## 4. Pruebas de estrés y regresión

Automatizadas con un arnés temporal (no incluido en el binario final) que
invoca los mismos métodos de `Files`/`App` que la entrada real:

- 100 ciclos abrir/buscar/cerrar en directorio pequeño: 0,06 s, máx. 2 hilos
  (solo durante el worker), 0 `memfd` vivos al final, `maps` 28, `fds` 8,
  `PSS_Anon` 256 KiB, sin crecimiento acumulativo.
- 100 ciclos sobre árbol grande (~15.000 archivos): 2,4 s, máx. 2 hilos,
  `maps` 30, `fds` 8, `PSS_Anon` ~1,2 MiB con `malloc_trim` (frente a ~4 MiB
  sin él), estabilizado y sin `memfd` vivos.
- 100 redimensionamientos alternando 760×500 y 1200×800: `maps` 26,
  `fds` 8, 0 `memfd`, `VmHWM` acotado, sin buffers retenidos por tamaño
  anterior.
- 100 cambios de tema: `maps` 26, `fds` 8, 0 `memfd`, `PSS_Anon` 228 KiB.
- Maximizar/restaurar: el estado se adapta al configure del compositor; al
  volver a reposo se liberan los buffers del tamaño anterior y del nuevo.
- Reposo 60 s: 0 ticks de CPU, 0 cambios de contexto, 1 hilo, 0 `memfd`.
- `cargo test --workspace` en rGUI y `cargo test --release` en rfiles: todo
  correcto (24 tests en rfiles).

## 5. Latencia de renderizado (proxy instrumentado temporalmente)

Mediana de frames con el panel de lista de 1584×1020 en escala 2× (el pico
incluye ruido del planificador; no es una garantía estadística):

| Modo | p50 | p95 | p99 |
|---|---:|---:|---:|
| Frame caliente, slot reutilizado | ~0,6 ms | 1,6–2,2 ms | 9,3–10,0 ms |
| Primer frame tras liberar SHM (recrea `memfd` + page faults) | ~7,4 ms | 7,5–8,3 ms | 11,3–11,6 ms |

El coste extra es un único frame tras el periodo de inactividad; en scroll o
interacción continua los buffers se reutilizan sin reasignar y el coste no
aparece. Si se prefiere prioridad absoluta a la latencia del primer frame,
`set_release_idle_buffers(None)` desactiva la política sin otros cambios.

## 6. Impacto en el compositor (GNOME Shell PID 20042, muestra ruidosa)

Snapshot único, KiB, delta contra línea base previa:

| Momento | ΔRSS | ΔPSS | ΔShared_Dirty |
|---|---:|---:|---:|
| Antes, con ventana ociosa (sin liberación) | +53.900 | +41.272 | +25.256 |
| Después, activo | +66.480 | +53.852 | +25.256 |
| Después, ocioso tras liberar | +8.304 | +8.304 | 0 |

`Shared_Dirty` del compositor vuelve a la línea base porque el mapping SHM
compartido desaparece también en el servidor; el residuo privado incluye
texturas/cachés del compositor y actividad ajena al cliente, por lo que no se
atribuye entero a `rfiles`.

## 7. Memoria privada (PSS_Anon)

- El residuo base del proceso es ~224–276 KiB (pila, heap mínimo, estado Wayland).
- Durante una búsqueda grande, `PSS_Anon` sube a ~5,6 MiB por el corpus/ranked;
  al cerrar bajan las referencias y `malloc_trim(0)` devuelve páginas libres
  de las arenas glibc creadas por el hilo corto. Sin `trim`, 100 ciclos
  dejaban ~4 MiB retenidos por arenas; con `trim`, ~1,2 MiB estables.
- Los buffers del renderer no son anónimos: son `memfd`/`Pss_Shmem`. No hay
  caches de fuentes ni glifos en heap: la fuente compilada es `include_bytes!`
  en sólo lectura y las `Strike` son préstamos sin asignación.

## 8. Limitaciones inevitables de Wayland

- Mientras la ventana está activa, un plano SHM de tamaño de panel debe
  contener los píxeles ARGB8888 completos: Wayland no permite framebuffers
  comprimidos ni alpha parcial sobre `wp_single_pixel_buffer` para texto
  arbitrario. Reducir más exigiría trocear la UI en muchas subsuperficies o
  degradar a RGB565 (no garantizado por todos los compositores y con pérdida
  de color/antialias); no se aplicó.
- `wl_buffer.release` es la única garantía de que el cliente puede destruir
  o reutilizar el almacenamiento. La liberación en reposo espera ese evento;
  en un compositor que no copie a textura y retenga el buffer hasta el
  siguiente commit, el slot seguirá ocupado y no se liberará (comportamiento
  conservador y correcto).
- La recreación tras reposo paga una asignación `memfd` y page faults en el
  primer frame; el compositor conserva su propia textura/copia para mostrar
  el contenido mientras tanto. No se puede forzar al compositor a liberar su
  caché desde el cliente.
- El tamaño real lo decide el configure del compositor (maximizado, mosaico,
  escala entera). Cualquier comparación debe fijar geometría lógica, escala,
  stride y formato; `smaps_rollup` solo no basta.
