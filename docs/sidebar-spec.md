# Sidebar de lugares, This PC y particiones

Estado: **implementado en rfiles**.

## Objetivo

La barra lateral reúne accesos directos navegables sin añadir widgets ni un
árbol de archivos adicional. Además de los lugares XDG, la papelera y la raíz
del sistema, debe mostrar **This PC** con icono de monitor y, debajo, todas
las particiones locales conocidas que estén montadas y sean accesibles.

## Orden de la barra lateral

De arriba abajo:

1. Home, con un chevron a la izquierda para plegar o desplegar sus
   subdirectorios.
2. Subdirectorios de Home, indentados 14 px: Desktop, Documents, Downloads,
   Pictures, Music y Videos.
3. Recycle Bin.
4. This PC, con un chevron a la izquierda para plegar o desplegar sus discos.
5. Particiones conocidas, indentadas 14 px bajo This PC y ordenadas por
   profundidad y ruta del punto de montaje.
6. Settings, fijado al pie y fuera del área desplazable.

Las filas con hijos reservan una canaleta izquierda de 24 px para el chevron;
el icono y el texto de todas las filas quedan alineados tras esa canaleta y
los hijos añaden la sangría de 14 px.

El ancho lógico del sidebar es de **212 px**. Cada entrada conserva la ruta
cruda (`PathBuf`) y un tipo de lugar explícito (`PlaceKind`) para elegir su
icono sin depender del texto visible.

## Migas de pan y última ubicación

- Las migas de pan comienzan siempre por el icono de monitor y `This PC`;
  ya no muestran `/` ni `root` como origen universal.
- Si la ruta está dentro de una carpeta estándar conocida, se usa esa
  carpeta como nivel superior: `Desktop` -> `This PC > Desktop`, y una
  subcarpeta sería `This PC > Desktop > docs`.
- Para el resto de rutas se usa el disco/partición como primer nivel y se
  omite el punto de montaje: `/etc` -> `This PC > sda35 > etc`;
  `/home/lucas` -> `This PC > sda4 > lucas`.
- Pulsar `This PC` abre la vista virtual; pulsar un disco o carpeta navega a
  esa ruta.
- Las ventanas normales guardan la última ubicación visitada (una carpeta o
  la propia vista This PC) en `$XDG_CONFIG_HOME/rfiles/last_location` y la
  reabren al iniciar. Un directorio pasado por línea de comandos tiene
  prioridad; el picker del portal no lee ni sobrescribe esta preferencia.

## Iconos

- **Desktop:** cuadrado de escritorio con una mini barra superior al estilo
  GNOME (barra oscura, indicador claro y marca de estado).
- **This PC:** monitor al estilo de Windows 11, con marco azul oscuro,
  pantalla en degradado cian/azul, cuello y base gris claro.
- **Particiones:** icono de unidad/disco con indicador.
- El resto de lugares mantiene sus iconos existentes.

## This PC

- Etiqueta visible: `This PC`.
- Icono: monitor con pantalla, cuello y base.
- Las particiones se muestran como hijos visualmente indentados de This PC.
- Al pulsar This PC se abre una **vista virtual** (no la carpeta raíz) con la
  ruta superior `This PC`.
- Arriba se muestra la sección **Folders (N)** con las carpetas estándar de
  Home: Desktop, Documents, Downloads, Pictures, Music y Videos, cada una
  accesible para navegar.
- Sus iconos se compilan como geometría desde `assets/icons/folders/*.svg` a
  `src/folder_icon_data.rs` mediante `tools/compile_svg.rs`, igual que los
  iconos de archivos: se dibujan con colores definidos en el SVG, nítidos a
  cualquier tamaño, sin parsear SVG en tiempo de ejecución.
- Las cabeceras **Folders** y **Devices and drives** llevan un chevron a la
  izquierda para plegar o desplegar su sección; el estado se conserva al
  redimensionar y la rueda recalcula el desplazamiento máximo.
- Debajo se muestra **Devices and drives (N)** con una tarjeta por disco:
  - icono genérico de disco duro;
  - nombre del dispositivo;
  - barra horizontal de ocupación;
  - texto de espacio disponible y capacidad total, por ejemplo
    `158 GB free of 187 GB`.
- La ocupación se consulta una vez al entrar o al pulsar refrescar (`F5`)
  mediante `statvfs` en Unix y `GetDiskFreeSpaceExW` en Windows; no se hace
  ninguna llamada de disco por fotograma. Si el espacio no se puede consultar,
  la tarjeta muestra `Space unavailable`.
- Doble clic, `Enter` u `Open` sobre una carpeta o disco navega a su ruta y
  continúa con la navegación normal. El menú contextual de cada disco ofrece
  las mismas acciones de lugar que el sidebar.
- La vista This PC conserva selección, teclado, rueda, pestañas e historial de
  navegación. Mientras está activa no permite crear carpetas, pegar, renombrar,
  borrar, arrastrar archivos como selección ni iniciar búsqueda recursiva.

## Particiones conocidas

### Detección

- **Linux:** se lee `/proc/self/mountinfo` una vez al iniciar rfiles, sin
  ejecutar `lsblk`, `df`, `mount` ni procesos externos. Se tienen en cuenta
  los montajes cuyo origen es un dispositivo bajo `/dev/`.
- Se excluyen dispositivos de bucle (`/dev/loop*`) y sistemas de archivos
  virtuales cuyo origen no es `/dev/` (`tmpfs`, `proc`, `sysfs`, `overlay`,
  etc.).
- Se admite cualquier dispositivo real, incluidas particiones (`sda1`,
  `nvme0n1p1`, `mmcblk0p1`), medios extraíbles (`sr0`, `sdb1`) y volúmenes
  mapeados (`/dev/mapper/...`).
- Las secuencias octales de `/proc/self/mountinfo` (`\040` para espacios,
  etc.) se decodifican antes de construir la ruta, preservando bytes no UTF-8.
- Un mismo dispositivo montado en varios puntos se muestra una sola vez; se
  conserva el punto de montaje más superficial (por ejemplo `/` frente a un
  bind mount más profundo).
- **Windows:** se enumeran las unidades lógicas disponibles mediante
  `GetLogicalDrives()` del sistema; cada letra es una entrada `X:\`.

### Presentación y apertura

- Etiqueta: solo el nombre del dispositivo, por ejemplo `sda1` o
  `nvme0n1p1`. No se muestra la ruta o punto de montaje en el sidebar. Si no
  cabe, se recorta visualmente con elipsis como el resto de entradas.
- Icono: unidad/disco con indicador.
- **Home** y **This PC** muestran un chevron a la izquierda: hacia abajo
  cuando sus hijos están visibles y hacia la derecha cuando están ocultos.
  Pulsar el chevron de Home pliega o despliega sus subdirectorios; el de
  This PC pliega o despliega las particiones. El resto de cada fila sigue
  abriendo el lugar correspondiente. Ambos estados se conservan durante la
  sesión de la ventana y la rueda del sidebar recalcula el área visible al
  plegar o desplegar.
- Clic izquierdo o `Open` en el menú contextual navega al punto de montaje en
  la pestaña actual y permite continuar explorando subcarpetas y archivos con
  toda la funcionalidad existente.
- Clic derecho abre el menú de lugar: `Open`, `Open in New Tab`,
  `Open in New Window`, `Open With` y `Properties`.
- Las particiones pueden recibir arrastres internos o externos como cualquier
  otro lugar navegable.
- Solo se listan particiones ya montadas y accesibles por el usuario actual.
  Las particiones sin montar no se montan automáticamente ni solicitan
  privilegios; requieren montarse con las herramientas del sistema y
  reiniciar rfiles para aparecer en la instantánea inicial.

## Desplazamiento si no caben

- El área entre el primer lugar y el separador de Settings se desplaza con la
  rueda cuando hay más entradas de las que caben.
- El desplazamiento avanza de fila en fila y se limita para que la última
  entrada quede completamente visible encima de Settings.
- Al redimensionar se conserva el desplazamiento válido; si ya caben todas las
  entradas, vuelve a cero.
- Los elementos parcialmente visibles no se pintan ni reciben clic, arrastre
  o menú contextual fuera del área visible. Settings nunca se desplaza ni se
  superpone con una fila.

## No objetivos

- No se muestran particiones desmontadas ni se ofrece formatear, montar,
  expulsar o administrar discos.
- No se consultan etiquetas de volumen ni UUID mediante utilidades externas.
- La lista es una instantánea del arranque; no hay monitorización continua de
  eventos de montaje.

## Validación

- Pruebas unitarias del parser de `mountinfo`: dispositivos reales, filtrado
  de `tmpfs`/`loop`, deduplicación de bind mounts, escapes octales y orden.
- Pruebas de geometría del sidebar y del desplazamiento máximo sin solapar
  Settings, y de las tarjetas/hit-testing de la vista This PC.
- Pruebas del cálculo de fracción de uso de un disco.
- Compilación y pruebas en local antes de desplegar en otros equipos.
