# rfiles — Especificación de arrastrar y soltar (fases 1–3)

Estado: **implementada en rfiles v1.5 y rgui-wayland v0.0.1**.  
Extiende `context-menus-spec.md`; no cambia el portapapeles interno existente.

## 1. Objetivo

Permitir arrastrar archivos y carpetas desde la lista de `rfiles`:

1. **Fase 1 — arrastre interno:** soltar sobre una carpeta del listado o un
   lugar de la barra lateral para moverla (Ctrl para copiar), incluyendo
   selecciones múltiples.
2. **Fase 2 — exportar a otras aplicaciones:** al sacar el arrastre de la
   ventana, iniciar un drag-and-drop Wayland real con `wl_data_device` y
   ofrecer `text/uri-list`, de modo que un navegador o un gestor de archivos
   externo reciba los archivos.
3. **Fase 3 — recibir de otras aplicaciones:** aceptar ofertas
   `text/uri-list` sobre la ventana y copiar al destino bajo el cursor
   (carpeta del listado, lugar de la barra lateral o carpeta actual).

No se añaden dependencias: se usan los protocolos core ya presentes en
`wayland-client`.

## 2. Política de acciones

- **Dentro de rfiles**: mover por defecto; con Ctrl pulsado al soltar, copiar.
- **Hacia fuera de rfiles**: el origen ofrece `copy | move` (`allow_move`).
  Si el destino elige `move`, al recibir `dnd_finished` el origen elimina los
  originales mediante `Task::Remove` (ignorando rutas que el destino ya haya
  movido). Navegadores eligen `copy`; gestores de archivos y otra ventana de
  rfiles pueden elegir `move`.
- **Desde fuera hacia rfiles**: el destino anuncia `copy | move` con
  preferencia `move`; según la acción seleccionada por el compositor ejecuta
  `Task::Transfer { cut: false }` (copy) o `{ cut: true }` (move). La oferta
  se finaliza con `App::finish_drop(accepted)` solo cuando la transferencia
  termina: así el origen no borra nada antes de que el destino acabe de
  mover/copiar; si falla (colisión, error), se destruye sin `finish`.
- Las colisiones de nombre mantienen la política existente: error seguro en
  la barra de estado, sin sobrescritura ni diálogo Replace.
- Un archivo no se puede soltar en su propia carpeta (se filtra antes de
  lanzar la tarea) ni una carpeta dentro de sí misma o de un descendiente
  (ya lo rechaza `fs::transfer`).

## 3. Toolkit Wayland (`crates/rgui-wayland`)

### 3.1 Protocolos y estados

- Bind a `wl_data_device_manager` (versión mínima 3 preferida) en el
  registro; `wl_data_device` se crea con `get_data_device(seat)`.
- El toolkit sigue siendo genérico: no conoce `PathBuf`, ni MIME de archivos,
  ni la noción de carpeta.

### 3.2 Entrada de puntero

- `InputEvent::PointerDown` incluye el `serial` del botón izquierdo.
- Se emiten `InputEvent::PointerUp` (con coordenadas y modificadores) y
  `InputEvent::PointerLeave`. `PointerMove`/`PointerUp` llevan `ctrl`, `shift`
  y `alt` del teclado para que la app decida copiar/mover sin consultar el
  toolkit.

### 3.3 Origen de arrastre externo (fase 2)

API pública:

```rust
pub fn start_drag(
    &mut self,
    serial: u32,
    data: Vec<(String, Vec<u8>)>,
    icon_label: &str,
    allow_move: bool,
) -> bool
```

- Crea un `wl_data_source`, ofrece cada MIME del vector y, si la versión es
  ≥3, fija `set_actions(Copy)` o `set_actions(Copy | Move)` según
  `allow_move`.
- Crea una superficie SHM pequeña como **drag icon** con el texto de
  `icon_label` (fuente bitmap del toolkit, tarjeta opaca redondeada) y la
  adjunta antes de `start_drag(source, origin, icon, serial)`.
- `serial` debe ser el del `button` que inició el arrastre; la app lo guarda
  desde `PointerDown`.
- En `wl_data_source.send` escribe los bytes del MIME solicitado en el fd
  recibido y lo cierra; nunca bloquea el bucle de eventos. Un MIME no
  ofrecido se cierra vacío.
- En `cancelled`/`dnd_finished` destruye la fuente, el icono y el buffer.
  `start_drag` devuelve `false` si falta `wl_data_device` o si ya hay un
  arrastre activo, sin cambiar el estado.

### 3.4 Destino de arrastre externo (fase 3)

- `wl_data_device` recibe `data_offer`/`enter`/`motion`/`leave`/`drop` y
  `wl_data_offer` acumula los MIME ofrecidos.
- Si la oferta incluye `text/uri-list`, se envía `accept(serial, "text/uri-list")`
  (y `set_actions(Copy | Move, Move)` en versión ≥3) en `enter` y `motion`;
  si no lo incluye se rechaza el hover.
- Eventos de entrada nuevos:

```rust
DragEnter { x: f64, y: f64, accepts: bool }
DragMove { x: f64, y: f64 }
DragLeave
DropData { x: f64, y: f64, text: String, moved: bool }
DragFinished { moved: bool }
```

- En `drop`, si el hover era aceptado, se crea una tubería, se llama a
  `receive("text/uri-list", write_fd)`, se cierra el extremo de escritura y
  un hilo lector vuelca los bytes (límite 8 MiB) en una cola compartida.
  El hilo escribe en un socket de despertar interno que `run_state` incluye en
  el `poll` junto al fd de Wayland y el `wake_fd` de la app; al despertar se
  emite `DropData { moved }` en el hilo principal (`moved` según el último
  `wl_data_offer.action`). La UI nunca se bloquea esperando al cliente
  origen.
- La oferta de drop permanece viva hasta que la app llama a
  `App::finish_drop(accepted)`. `accepted = true` envía `finish` (v3), lo que
  dispara `dnd_finished` en el origen; `false` la destruye sin confirmar.
- En `wl_data_source`, `action` guarda la acción seleccionada y
  `dnd_finished` emite `DragFinished { moved }` tras limpiar origen e icono.
- No se implementa selección/portapapeles del sistema en esta fase.

## 4. rfiles (`rfiles/src/main.rs`, `rfiles/src/fs.rs`)

### 4.1 Gesto y estado

- `PointerDown` izquierdo sobre una fila selecciona como hasta ahora y
  registra `PendingDrag { paths, start, serial, copy }`. Si la fila no estaba
  seleccionada, se selecciona solo esa; si ya pertenece a la selección
  múltiple, se arrastra toda la selección.
- El arrastre no se activa hasta superar 6 px de distancia, preservando el
  clic y el doble clic.
- Con `dragging` activo, `PointerMove` calcula el destino bajo el cursor y
  pinta resaltado:
  - fila de carpeta no rota → esa carpeta;
  - ítem de la barra lateral → ese lugar;
  - cualquier otra zona (cabecera, barra superior, estado, fila no carpeta) →
    sin destino, se cancela al soltar.
- El borrador visual resalta el destino (borde `ACCENT` sobre relleno
  `SELECT`), muestra en la barra de estado
  `Move N items to <nombre>` / `Copy N items to <nombre>` y arrastra un
  **fantasma** junto al cursor (`GhostIcon`, 176×32 lógicos) con el icono y
  nombre del archivo, o la carpeta y `N items` para selección múltiple.
- El fantasma usa una única superficie SHM del toolkit (`App::set_ghost`),
  hermana del overlay y con id de slots propio. Al moverse solo se actualiza
  su posición de subsurface, sin recrear buffers; se destruye al soltar,
  cancelar o salir de la ventana. Si el modo híbrido no está disponible, el
  arrastre sigue funcionando sin fantasma.
- Atajos de teclado asociados en `docs/shortcuts.md` (`Ctrl+C/X/V`,
  `Ctrl+Shift+N`, `F2`, `Delete`, `Backspace`, `Alt+flechas`).
- `PointerUp`: si había arrastre activo y destino válido, lanza
  `Task::Transfer { paths, dest, cut: !ctrl }` en el worker existente,
  cerrando menús y recargando al terminar. Con Ctrl se copia; sin Ctrl se
  mueve. Después limpia el estado y repinta.
- `PointerLeave` con arrastre activo: construye la lista `text/uri-list`,
  llama a `App::start_drag(serial, ...)` con etiqueta (`<archivo>` o
  `N items`) y limpia el arrastre interno. Si `start_drag` falla, muestra
  error en la barra de estado. Con `PointerLeave` antes del umbral se cancela
  el pendiente.

### 4.2 Codificación y decodificación de `text/uri-list`

En `fs.rs`, con pruebas unitarias:

- `uri_list(paths) -> Vec<u8>`: una URI `file://<ruta>` por línea terminada en
  `\r\n`; la ruta absoluta se codifica byte a byte (UTF-8 o bytes crudos) con
  percent-encoding de todo lo que no sea ASCII alfanumérico o `-._~/`.
  Host vacío (`file:///...`).
- `parse_uri_list(bytes) -> Vec<PathBuf>`: separa por `\r\n`/`\n`, ignora
  líneas vacías y comentarios que empiezan por `#`, acepta host vacío o
  `localhost`, exige ruta absoluta `file:///...`, decodifica `%XX` a bytes
  crudos (`OsStringExt`), rechaza `%` inválido, bytes NUL y esquemas ajenos.
  Deduplica conservando el orden.

### 4.3 Resaltado y recepción (fase 3)

- `DragEnter`/`DragMove`: guardar posición y destino bajo el cursor; si
  `accepts` es true, resaltar destino y mostrar `Drop to copy into <nombre>`
  (o `Drop files here` sobre el listado); si no, no resaltar.
- `DragLeave`: limpiar resaltado y repintar.
- `DropData`: limpiar resaltado; parsear URIs; si no hay rutas válidas,
  mostrar `Unsupported drop data`.
  - Carpeta del listado o lugar de sidebar bajo `(x, y)` → ese destino.
  - Listado (cabecera, filas no-carpeta o fondo) → carpeta actual.
  - Barra superior o de estado → ignorar con aviso `Drop cancelled`.
  - Lanzar `Task::Transfer { paths, dest, cut: moved }`; al terminar la tarea
    se llama a `App::finish_drop(!error)`. Si no hay destino o falla, se
    destruye la oferta sin confirmarla.
- Si un diálogo/menú está abierto al recibir `DropData`, se ignora con
  aviso y `finish_drop(false)`; no se cierra el diálogo.
- El resaltado externo muestra `Drop to move into <nombre>` cuando la acción
  seleccionada es Move; en la práctica el texto base es `Drop to copy into`.

## 5. Fuera de alcance

- Deshacer un move hacia una aplicación externa (el destino es desconocido).
- Arrastrar desde la barra lateral o la barra de ruta.
- Auto-scroll durante el arrastre fuera del área visible.
- Portapapeles del sistema (`wl_data_device.set_selection`); rfiles usa un
  archivo compartido propio para `Ctrl+C/X/V` entre ventanas. Gestores de
  descargas, progreso por archivo o cancelación de transferencias en curso.
- Diálogo de colisión, duplicar con nombre alternativo o deshacer.

## 6. Criterios de aceptación / pruebas

- `cargo test --workspace` incluye pruebas de:
  - `uri_list` con espacio, acentos, `%`, `#`, varios archivos y nombre no
    UTF-8;
  - `parse_uri_list` con CRLF/LF, comentarios, `localhost`, `%XX`, MIME no
    soportado y entradas inválidas;
  - resolución de destino de drop (fila carpeta, fila archivo, sidebar,
    listado, barra) mediante una función pura testeable.
- `cargo check --workspace` sin warnings nuevos.
- `state::tests::ghost_rect_follows_cursor_and_clamps_inside_window`
  comprueba el seguimiento y el recorte del fantasma dentro de la ventana.
- Prueba manual en Mutter (GNOME Shell) y, si está disponible, wlroots:
  1. Arrastrar un archivo a una subcarpeta del listado → se mueve; Ctrl →
     se copia.
  2. Con selección múltiple, arrastrar uno seleccionado → se mueven todos.
  3. Soltar sobre un lugar de la barra lateral → se mueve/copia allí.
  4. Soltar en zona inválida o pulsar y arrastrar < 6 px → no ocurre nada.
  5. Sacar el arrastre fuera de la ventana y soltar en Firefox/Chromium o
     Nautilus → el destino recibe la URI y copia/abre el archivo; el original
     permanece.
  6. Arrastrar un archivo desde Nautilus hacia una fila de carpeta o la barra
     lateral de rfiles → se copia en el destino; sin bloqueo de UI; colisión
     reporta error.
