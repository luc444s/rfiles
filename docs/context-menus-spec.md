# rfiles — Especificación de menús contextuales y operaciones de archivos

Estado: **implementada en rfiles v1.1**.  
Fase: extensión de rfiles v1. El drag and drop, fuera de alcance aquí, se
especifica e implementa en `drag-and-drop-spec.md` (fases 1–3).  
Desviaciones documentadas: las colisiones de destino devuelven error seguro sin sobrescritura (aún sin diálogo Replace/Skip/Cancel); Rename usa diálogo modal en lugar de edición inline; el portapapeles es interno y no del sistema.

## 1. Objetivo

Añadir a `rfiles` menús contextuales clásicos, similares a GNOME Files, para
operar sobre el directorio actual y sobre archivos/directorios seleccionados,
manteniendo la arquitectura ligera, CPU-only, orientada a eventos y sin
superficies por widget.

El menú debe ser compacto, plano, sin sombras, desenfoques, animaciones ni
transparencias decorativas. El texto y los iconos reutilizan los recursos ya
compilados y las primitivas CPU existentes.

## 2. Alcance

### Incluido

- Clic derecho sobre el área vacía del listado (fondo del directorio).
- Clic derecho sobre una entrada de la lista.
- Clic derecho sobre una selección múltiple.
- Navegación del menú con ratón y teclado.
- Submenús de un nivel para «Open With».
- Operaciones de archivos y directorios indicadas en las secciones 4 y 5.
- Feedback en la barra de estado y recarga de la lista tras operaciones.
- Gestión de errores, permisos, enlaces simbólicos, nombres no UTF-8 y
  desaparición de archivos durante una operación.

### Fuera de alcance en esta fase

- Integración con el portapapeles del sistema (se usa un portapapeles interno
  de rfiles; una fase posterior puede sincronizarlo con `wl_data_device`).
- Drag and drop entre ventanas.
- Papelera remota, montajes, GVFS, SMB, MTP o administración de permisos.
- Borrado permanente.
- Vista de propiedades recursiva o cálculo de tamaño de directorios grandes.
- Diálogo avanzado de opciones de compresión (formatos múltiples).
- Persistencia de ventanas múltiples o pestañas.
- Menús contextuales de la barra superior (no forman parte del requisito
  actual). Los menús de los lugares del sidebar se especifican en
  `sidebar-spec.md`.

## 3. Entrada y presentación del menú

### 3.1 Disparadores

- **Botón secundario del ratón** (`BTN_RIGHT`, evdev 0x111 / Wayland button
  273) al liberar o pulsar; se especifica **pulsación** para respuesta
  inmediata, con las mismas coordenadas que el evento de puntero.
- **Tecla Menú** o **Shift+F10** abre el menú para la selección actual; si no
  hay selección, abre el menú del directorio actual.
- Click derecho sobre una fila no seleccionada la selecciona primero y luego
  abre el menú de esa entrada.
- Click derecho sobre una fila ya seleccionada conserva toda la selección y
  abre el menú de selección múltiple.
- Click derecho sobre el espacio vacío del listado, o sobre una zona sin fila
  bajo el encabezado, conserva la selección actual y abre el menú de fondo del
  directorio; si no hay selección, el menú trabaja sobre el directorio actual.
- Click derecho sobre un lugar de la barra lateral abre su menú de lugar
  según `sidebar-spec.md`; la barra superior no abre estos menús.

### 3.2 Geometría y pintado

- Ancho lógico fijo: **240 px** (puede reducirse si la ventana es más estrecha).
- Altura de ítem: **28 px**; separador: 1 px con 5 px arriba y 5 px abajo.
- Padding horizontal: 10 px; icono opcional 14×14 px a la izquierda; atajo o
  flecha de submenú a la derecha.
- Posición inicial: cursor desplazado 6 px; si no cabe a la derecha/abajo se
  recoloca dentro de la ventana antes de mostrarse. Nunca se recorta el menú.
- El menú se pinta por encima de todas las regiones de contenido. Para no
  duplicar superficies ni crear una por ítem, se permite **una única superficie
  overlay SHM bajo demanda**, propiedad del toolkit, con input region vacía
  (el toplevel sigue recibiendo los eventos) y destrucción/reclamación al
  cerrar el menú. Si el menú cabe completamente dentro de una región existente
  y no cruza regiones, puede pintarse en esa misma región; la decisión se
  medirá con el mismo método que el resto de rfiles.
- El fondo del menú es opaco; borde de 1 px; texto normal, deshabilitado en
  gris; ítem resaltado con el color de selección existente. Sin animaciones.
- Un submenú se presenta como un segundo panel del mismo overlay, a la derecha
  o a la izquierda si no hay espacio, desplazado por encima del primer panel.

### 3.3 Teclado y cierre

- `Up`/`Down`: ítem anterior/siguiente habilitado con wrap.
- `Home`/`End`: primero/último ítem habilitado.
- `Enter`/`Space`: activa el ítem; en un ítem con submenú lo abre.
- `Right`/`Left`: entra/sale de un submenú.
- `Escape`: cierra el submenú actual o el menú.
- `Tab`/`Shift+Tab` no mueven el foco fuera del menú mientras está abierto.
- Click fuera del menú, pérdida de foco de ventana, `Leave` con botón no
  pulsado, redimensionado o navegación cierran el menú.
- Al abrirse, el primer ítem habilitado queda resaltado solo si se abrió por
  teclado; con ratón se resalta el ítem bajo el cursor únicamente tras
  movimiento o al pulsarlo, evitando selección accidental.
- `Escape` durante una operación modal/diálogo cancela si es seguro; nunca
  cancela una operación ya iniciada en worker sin protocolo de cancelación.

## 4. Menú sobre fondo del directorio

Orden exacto (los separadores se indican como `---`):

```text
New Folder…
---
Open With >
Paste
---
Properties
```

### New Folder…

- Abre un diálogo modal ligero con un campo de texto y botones `Cancel` /
  `Create`.
- Nombre inicial vacío; no se permiten `/` ni NUL; nombre vacío o `.`/`..`
  rechazados con error inline.
- Se preserva el nombre como bytes de sistema; la entrada de texto es UTF-8
  y los nombres no UTF-8 existentes no se reinterpretan.
- Se crea con el worker en el directorio actual; al terminar correctamente se
  recarga la lista, se selecciona la nueva carpeta si es visible y se muestra
  el resultado en la barra de estado.
- Si ya existe, se informa `A file or folder named … already exists` sin
  sobrescribir.
- Deshabilitado si el directorio actual no existe, está cargando o no es
  escribible según una comprobación previa; el error real de permisos del
  worker sigue siendo la fuente de verdad.

### Open With >

- Submenú del directorio actual abierto como ubicación en la aplicación
  predeterminada del sistema (normalmente el gestor de archivos configurado
  por XDG). Se invoca con `xdg-open <ruta-actual>` en un proceso hijo
  desacoplado, sin bloquear el hilo gráfico.
- El submenú muestra al menos `Default Application` y, si está disponible el
  nombre resuelto por `xdg-mime`/entorno, el nombre de la aplicación. No se
  añade un selector de aplicaciones completo en esta fase.
- Si no se puede lanzar el proceso o la ruta desapareció, se muestra el error
  en la barra de estado.

### Paste

- Habilitado solo si el portapapeles interno contiene entradas y el
  directorio actual es escribible.
- Ejecuta una copia o movimiento según el modo guardado en el portapapeles,
  terminando en el directorio actual.
- Tras completar, recarga la lista y selecciona los elementos pegados si
  siguen visibles. Un fallo parcial deja los elementos ya creados y muestra
  un resumen de error; no se hace rollback destructivo.

### Properties

- Abre el diálogo de propiedades del **directorio actual**, no de la selección.
- Contenido mínimo: ruta completa (mostrada con reemplazo si no es UTF-8),
  tipo `Directory`, tamaño `—`, fecha de modificación, permisos en octal,
  propietario/grupo numéricos, número de entradas directas (calculado en
  worker; si falla se muestra `—`).
- Solo lectura; se cierra con `Close`, `Escape` o click fuera.

## 5. Menú sobre archivos/directorios seleccionados

Orden exacto:

```text
Open With >
Open With > Run as Program
---
Cut
Copy
---
Move To…
Copy To…
---
Rename…
---
Compress…
---
Move to Trash
---
Properties
```

### Reglas de selección múltiple

- Si hay una sola entrada seleccionada, se aplica el menú de archivo completo.
- Con varias entradas:
  - `Open With > Default Application` solo se habilita si todas comparten una
    operación de apertura razonable; si son mixtas, se abre una ventana por
    elemento con la aplicación predeterminada o se deshabilita el ítem con
    explicación en tooltip/estado. Decisión de esta spec: **se abre cada
    elemento con su aplicación predeterminada** salvo que alguna entrada sea
    inválida.
  - `Run as Program` se deshabilita si no hay exactamente un archivo regular
    ejecutable.
  - `Cut`, `Copy`, `Move To…`, `Copy To…`, `Compress…`, `Move to Trash`
    actúan sobre toda la selección.
  - `Rename…` solo se habilita con exactamente una entrada.
  - `Properties` con varias entradas muestra un resumen agregado: número de
    elementos, tamaño total de archivos regulares (sin contar recursivamente
    directorios), y lista corta de hasta 3 nombres; no se abre una ventana por
    archivo.
- Las acciones no válidas para una entrada concreta fallan de forma explícita
  y reportan el error; nunca se ignora silenciosamente una entrada de la
  selección.

### Open With > Default Application

- Abre la entrada con la aplicación predeterminada del sistema para su tipo
  MIME. Implementación inicial reutiliza `xdg-open <ruta>` en un proceso hijo
  desacoplado, con la ruta cruda del archivo (nunca su representación lossy).
- Para directorios, el mismo ítem abre el directorio en la aplicación
  predeterminada de directorios; si se prefiere, en la fila de un directorio
  el submenú puede mostrar `Open` en lugar de `Open With`, pero la operación
  será equivalente.
- No bloquea el hilo gráfico ni espera al proceso hijo; si `xdg-open` no
  existe o falla al lanzarse, error en barra de estado.

### Open With > Run as Program

- Habilitado solo para exactamente un archivo regular con bit de ejecución
  (`mode & 0o111 != 0`), no para directorios, enlaces simbólicos rotos ni
  archivos sin permiso de ejecución.
- Ejecuta directamente el archivo con `std::process::Command` desde su
  directorio padre, sin shell intermedio, sin terminal y sin bloquear la UI.
- Entradas `stdin`/`stdout`/`stderr` no se conectan a la interfaz; si el
  programa requiere terminal se documenta como limitación.
- Un error de `spawn` se muestra en la barra de estado.

### Cut / Copy

- Guardan en memoria la lista de rutas crudas (`PathBuf`) como portapapeles
  interno de rfiles, junto con el modo `Cut` o `Copy`.
- `Cut` marca visualmente los elementos cortados (atenuación simple, sin
  animación) hasta que se peguen o se cambie el portapapeles; `Copy` no altera
  la lista visual.
- No mueven ni borran nada en el momento de pulsar.
- `Paste` está disponible en el menú de fondo y en el de una carpeta si se
  añade en el futuro; en esta fase el destino es el directorio actual.
- El portapapeles interno no usa el portapapeles del compositor ni persiste
  al cerrar la aplicación.

### Move To… / Copy To…

- Abren un diálogo de destino con campo de ruta editable y botón
  `Move Here`/`Copy Here` y `Cancel`, además de una lista compacta de lugares
  XDG reutilizada de la barra lateral.
- El campo admite rutas absolutas, relativas al directorio actual, `~` y
  `~/…`; se valida que el destino exista, sea directorio y sea distinto de
  origen.
- La operación se ejecuta en worker. Para mover dentro del mismo filesystem se
  usa `rename`; si cruza filesystems se copia y solo se elimina el origen
  después de que la copia completa haya tenido éxito.
- Copiar un directorio dentro de sí mismo se rechaza con error antes de crear
  nada.
- Nombres existentes en destino: política explícita de esta fase: pedir
  confirmación modal con `Replace`, `Skip`, `Cancel`; para selección múltiple
  se aplica la misma respuesta al resto de colisiones. Nunca se sobrescribe
  silenciosamente.
- El botón de cierre de la app durante una operación en curso no mata el
  worker a mitad de copia; se permite terminar o se muestra confirmación. La
  especificación de implementación debe garantizar que no queden archivos
  temporales huérfanos.

### Rename…

- Edición inline sobre la fila seleccionada (no un diálogo nuevo si la fila está
  visible); si no está visible, se hace scroll para mostrarla.
- El nombre se edita como texto Unicode; si el nombre original no es UTF-8
  válido, se muestra su representación lossy y un aviso `Name is not valid
  UTF-8; confirm only if you want to replace it`. Al confirmar se usa el texto
  introducido como bytes UTF-8; cancelar conserva los bytes originales.
- No se permiten separadores `/`, NUL, cadena vacía, `.` ni `..`.
- Renombrar no cambia mayúsculas/minúsculas de forma especial; en un sistema
  sensible a mayúsculas el cambio `foo` ↔ `FOO` se realiza con la operación
  estándar `rename` y se informa si falla.
- Si el destino existe, no se sobrescribe; error explícito.
- `Enter` confirma, `Escape` cancela, `Tab` no abandona el campo.

### Compress…

- Abre un diálogo con nombre de archivo propuesto
  `<nombre-seleccionado>.tar.gz` (para selección múltiple,
  `<directorio-actual>.tar.gz` o `archive.tar.gz`) y botones `Compress` /
  `Cancel`.
- Fase inicial: formato **`.tar.gz`** únicamente; se crea en el directorio
  actual. El archivo de salida no puede existir previamente.
- La implementación puede invocar la utilidad estándar `tar` en el worker
  (`tar -czf ... -- ...`) con argumentos separados, nunca una shell; si `tar`
  no está disponible, se muestra error y no se crea el archivo. Esta dependencia
  de ejecución externa se documentará en la auditoría de dependencias.
- Al terminar correctamente: recargar la lista, seleccionar el archivo
  resultante y mostrarlo en estado. Un fallo deja el archivo temporal/parcial
  eliminado si es seguro.
- No se implementan contraseñas, formatos zip/7z ni compresión incremental.

### Move to Trash

- Mueve la selección a la papelera conforme a la especificación FreeDesktop
  Trash, usando `$XDG_DATA_HOME/Trash/files` y `$XDG_DATA_HOME/Trash/info`
  (o `~/.local/share/Trash` por defecto) cuando el archivo está en el mismo
  filesystem que la papelera de usuario.
- Para otros filesystems, se usa la papelera `.Trash-${uid}` del punto de
  montaje si es posible; si no se puede implementar de forma segura, se
  informa el error y no se borra permanentemente.
- Se escribe el `.trashinfo` con ruta original codificada según la spec antes
  de completar la operación; nombres no UTF-8 se manejan con la codificación
  porcentual de bytes correspondiente.
- No sigue enlaces simbólicos: mueve el propio enlace.
- Si el archivo ya no existe o pertenece a otro usuario, error explícito.
- Tras completar, recargar y limpiar selección; si falla parte del lote,
  mostrar resumen y recargar para reflejar el estado real.

### Properties

- Para una entrada: nombre original y representación lossy si difieren, ruta,
  tipo (`File`, `Directory`, `Symbolic Link`, `Broken Link`), tamaño de archivo
  regular, fecha de modificación, permisos octales, uid/gid numéricos y, si
  es enlace simbólico, destino (`read_link` crudo + representación lossy).
- Para directorios: tipo `Directory`, tamaño `—`, número de entradas directas
  calculado en worker (no recursivo).
- Para selección múltiple: resumen agregado descrito en la sección 5.
- Diálogo no editable; `Close`/`Escape`.

## 6. Arquitectura y trabajadores

- **Separación de capas**: el modelo de archivos y las operaciones viven en
  `rfiles/src/fs.rs` sin tipos GUI; el menú y los diálogos son estado de la UI
  en `main.rs`. No se introduce una librería de widgets ni un runtime async.
- **Trabajadores bajo demanda**: toda operación de disco potencialmente lenta
  (crear carpeta, copiar/mover, papelera, comprimir, propiedades de directorio)
  se ejecuta en un `std::thread` creado para esa operación y finalizado al
  terminar. Para operaciones de un solo archivo triviales puede usarse el
  worker existante de escaneo, pero nunca bloquear el bucle Wayland.
- **Despertar**: cada worker envía su resultado por el canal existente y
  escribe un byte en el self-pipe/`UnixStream` de rfiles; el bucle sigue
  bloqueado en `poll` sobre Wayland + wake fd mientras no haya eventos.
- **Generación y cancelación**: cada trabajo lleva un `id`; resultados de
  generaciones obsoletas se ignoran. Las operaciones de archivos se completan
  aunque la UI cambie de directorio; la recarga solo afecta al directorio
  actual si sigue siendo visible.
- **Errores**: se presentan en la barra de estado con ruta cruda/visible y
  mensaje del sistema; no se usan panics ni se pierde la selección por un
  error. Los errores parciales de lotes se resumen.
- **Sin polling**: ningún temporizador ni hilo residente para menús, progreso
  o recarga. El progreso, si se añade en una fase posterior, será por eventos
  del worker.

## 7. Toolkit y superficies

Cambios mínimos previstos en `rgui-wayland` (a implementar en la fase):

1. Entregar al callback de rfiles eventos de botón derecho y liberación, y
   movimiento de puntero con coordenadas lógicas para hover/submenús.
2. Permitir una capa overlay agrupada de un solo menú/diálogo, con input
   region vacía, usando el mismo mecanismo de buffers liberados de forma
   diferida (`wl_buffer.release`) que los paneles existentes.
3. Mantener el modo de un solo buffer por región y la reclamación de la
   superficie overlay al cerrar.
4. No crear una superficie por ítem, submenú, fila de diálogo o icono.
5. No añadir dependencias de UI, fuentes, portapapeles del sistema ni
   bibliotecas de archivo. Las utilidades externas permitidas por esta spec
   son `xdg-open`, `tar` y, solo como fallback documentado, `gio trash` si se
   decide no implementar directamente la papelera; la implementación deberá
   justificar en la auditoría cuál de estas se usa.

### Presupuesto de memoria/rendimiento

- Menú cerrado: cero buffers adicionales, cero commits, cero CPU en reposo.
- Menú abierto: como máximo un overlay SHM agrupado; el menú se pinta en un
  buffer cuyo tamaño es el rectángulo del menú más el submenú activo, no la
  ventana completa.
- Los cambios de resaltado de ítem deben redibujar solo la región del menú
  afectada; no deben repintar la lista ni la ventana.
- Tras cerrar y recibir los releases, el overlay y sus buffers se reutilizan
  o se destruyen para no retener capacidad ociosa.
- El objetivo es mantener las mismas métricas en reposo de rfiles v1 y no
  empeorar el PSS de la lista al abrir/cerrar menús repetidamente.

## 8. Pruebas de aceptación

Se deberán cubrir como mínimo:

- Click derecho en zona vacía muestra el menú de directorio con el orden
  exacto y estados de `Paste`/`New Folder`.
- Click derecho en archivo, carpeta, enlace simbólico y enlace roto muestra
  las acciones correctas; `Run as Program` solo con archivo ejecutable único.
- Multiselección: conservar selección, habilitar/deshabilitar Rename y
  ejecutar acciones sobre todos los elementos.
- `Escape`, click fuera, resize y cambio de directorio cierran el menú y
  liberan el overlay.
- Teclado: `Shift+F10`/Menú, flechas, Enter, submenús y `Home`/`End`.
- New Folder: nombre válido, duplicado, vacío, permisos insuficientes, nombre
  no UTF-8 no reinterpretado.
- Rename: cancelación, duplicado, ruta inválida, archivo desaparecido,
  nombre no UTF-8.
- Copy/Cut/Paste: archivo, directorio, enlace simbólico, copia dentro de sí
  mismo, colisiones con Replace/Skip/Cancel, movimiento entre filesystems.
- Move To/Copy To: destino inválido, relativo, `~`, selección múltiple.
- Compress: `.tar.gz` válido, salida existente, `tar` ausente, cancelación.
- Move to Trash: `.trashinfo` correcto, nombres no UTF-8, enlace simbólico,
  archivo inexistente, otro filesystem sin papelera segura.
- Properties: archivo, directorio, enlace roto, selección múltiple y cálculo
  de número de entradas en worker.
- Operaciones lentas no bloquean el event loop; resultado de worker obsoleto
  no pisa el directorio actual.
- Ausencia de asignaciones en estado estable del menú abierto (hover y
  teclado); sin hilos residuales tras cerrar; idle CPU cero.
- Auditoría de superficies: máximo de superficies y buffers con menú
  cerrado/abierto, y liberación correcta tras `wl_buffer.release`.

## 9. Decisiones explícitas y alternativas descartadas

- **No usar GTK/GIO/Menu de sistema**: añadiría bibliotecas pesadas y otro
  modelo de ventanas; el menú se pinta con las primitivas existentes.
- **No crear una superficie por ítem**: aumenta objetos Wayland y trabajo del
  compositor; se agrupa en un overlay temporal.
- **No portapapeles del sistema en esta fase**: requiere `wl_data_device` y
  negociación de MIME; se pospone para no complicar la primera entrega.
- **No borrado permanente ni papelera remota**: se prioriza seguridad y
  compatibilidad con FreeDesktop Trash.
- **No renombrar/borrar desde el hilo gráfico**: todas las mutaciones van a
  worker para evitar bloqueos y conservar la respuesta de la UI.
- **No sobrescritura silenciosa**: cualquier colisión exige decisión
  explícita; nunca se pierde un archivo por una operación accidental.

## 10. Criterios para considerar terminada la implementación futura

1. Todos los flujos de las secciones 4 y 5 funcionan con ratón y teclado.
2. No hay bloqueos del bucle Wayland durante operaciones lentas; el estado
   se actualiza por eventos de worker.
3. Los errores de permisos, rutas inexistentes, enlaces simbólicos y nombres
   no UTF-8 se manejan sin panic y conservando los bytes originales.
4. Las pruebas de aceptación pasan en Wayland a escala 1× y 2×.
5. La memoria en reposo no empeora respecto a v1 y el menú abierto usa como
   máximo un overlay agrupado y acotado.
6. La documentación de usuario, dependencias externas y limitaciones queda
   actualizada.
