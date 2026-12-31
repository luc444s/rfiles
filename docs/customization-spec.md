# Personalización de temas, colores e iconos — especificación

**Estado: implementación funcional con las desviaciones indicadas al final.**

Este documento define la personalización visual de rfiles desde la UI de
Settings: editor de colores, galería/editor de iconos con importación de SVG y
generación de iconos geometrizados. Todo queda dentro de **Settings → Themes**
(antes Appearance), organizado en pestañas internas.

## 1. Objetivos y restricciones

### Objetivos

- Editar los colores del tema activo visualmente, con vista previa en vivo.
- Ver una galería de todos los roles de iconos, importar SVG y editar cada icono
  (reemplazar, recolorear, geometrizar, restaurar) sin salir de Settings.
- Generar versiones geometrizadas de SVG normales y permitir que sustituyan a
  los iconos nativos.
- Mantener la ligereza de rfiles: sin SVG en render, sin parser SVG/JSON en
  runtime, sin hilos ni procesos adicionales.

### Restricciones no negociables

1. **Cero SVG durante el render.** Los SVG se compilan a `IconOp`/RPACK al
   importar o editar. El dibujo usa únicamente geometría estática o
   `PreparedIcon`.
2. **Sin parser JSON genérico en runtime.** La configuración de usuario usa
   formatos fijos (`rol=#RRGGBB`, líneas `clave=valor`), parseados una sola vez
   al arrancar sobre estructuras de tamaño fijo.
3. **RAM estable.** En reposo el coste extra es un `Palette` (~88 bytes) y los
   overrides de color activos; los SVG fuente y el estado de edición solo viven
   en disco o mientras el modal está abierto y se liberan al cerrarlo.
4. **Sin dependencias nuevas pesadas.** Se reutilizan `rgui-iconc`,
   `rgui-icons` y el toolkit rGUI.
5. **El dibujo nativo sigue siendo el fallback** para cualquier rol no definido
   por un pack o por un override.
6. **Cambios en `vendor/rgui-*`** (por ejemplo el compilador SVG) deben quedar
   confinados a `src`, conservar `Cargo.toml`/rutas de tests y quedar listos
   para sincronizar con rGUI; no se publica nada sin autorización.

## 2. Estructura de Settings

La barra lateral de Settings conserva sus secciones. La sección **Appearance**
pasa a mostrarse como **Themes** (mismo índice y misma sección de código si se
prefiere, solo cambia la etiqueta visible).

Dentro de **Themes** hay una barra de pestañas internas en la parte superior del
contenido:

```
Themes | Colors | Icons
```

- La pestaña activa se resalta con `SELECT`/`ACCENT`, igual que la navegación
  lateral.
- Cambiar de pestaña conserva el scroll de cada una (`theme_tab_scroll[3]`) y
  cierra desplegables/diálogos abiertos de la pestaña anterior.
- El modal mantiene el tamaño actual (`760×720` máx., `NAV_W=176`,
  `HEADER_H=64`, `FOOTER_H=58`). El contenido útil mide `544 px` de ancho; la
  barra de pestañas ocupa `34 px` y el scroll de sección empieza debajo.
- `Done`, `Esc` y clic fuera cierran Settings. Si hay un diálogo interno abierto
  (importar icono, selector de color), `Esc` cierra primero ese diálogo.

### 2.1 Pestaña `Themes`

Contenido actual de Appearance sin cambios funcionales:

- Lista de temas (4 visibles con scroll): Porcelain, Dark, Catppuccin, Nord y
  temas personalizados de build-time.
- Selector de fuente.
- Selector de pack de iconos (Native, RFiles, Bootstrap, packs de usuario),
  ahora con un botón **Manage…** que abre la pestaña `Icons`.
- Si hay overrides de color activos, una fila indica **“Custom colors active”**
  con botón **Edit** (abre `Colors`) y **Reset**.

### 2.2 Pestaña `Colors`

Editor visual del tema activo.

#### Distribución

1. Cabecera: tema base actual y botones **Reset to theme** / **Copy from
   theme…** (desplegable con los presets y temas cargados).
2. Cuadrícula de roles: 22 muestras en 2 columnas (11 filas), cada una con
   nombre del rol, swatch de color y valor `#RRGGBB`.
3. Panel del rol seleccionado (debajo o al lado según espacio):
   - Vista previa del rol en contexto (muestra grande + texto de ejemplo).
   - Área de saturación/brillo (SV) de `160×96` y barra de tono (H) de
     `160×14`.
   - Sliders `R`, `G`, `B` (`0–255`) con valor numérico.
   - Campo hexadecimal `#RRGGBB` con edición por teclado.
   - Botones **Apply** y **Revert**; el cambio se aplica en vivo al mover el
     selector, pero solo se persiste al confirmar o al cerrar el modal.

#### Roles

Exactamente los 22 roles de `Palette`:

`top`, `side`, `list`, `status`, `border`, `text`, `muted`, `faint`, `accent`,
`select`, `field`, `folder`, `folder_tab`, `paper`, `paper_edge`, `close_bg`,
`close_ink`, `surface`, `header`, `cursor`, `error`, `on_accent`.

#### Comportamiento

- Al cambiar un color se repinta toda la ventana (regiones + overlay) sin crear
  superficies ni hilos.
- Los overrides se guardan en `$XDG_CONFIG_HOME/rfiles/colors` (o
  `$HOME/.config/rfiles/colors`), formato fijo:
  ```
  accent=#58a6e0
  select=#3a5569
  ```
  Solo se escriben los roles modificados respecto al tema base; archivo
  atómico con temporal por proceso, como el resto de preferencias.
- Al arrancar: se aplica el tema guardado y después se superponen los overrides
  válidos. Líneas desconocidas, roles inválidos o colores mal formados se
  ignoran; el resto sigue funcionando. Nunca se falla el arranque por esto.
- Cambiar de tema base en `Themes` mantiene los overrides de color (se aplican
  sobre el nuevo tema). **Reset to theme** los borra.
- Contraste: no se bloquean combinaciones de bajo contraste; el ejemplo del
  panel ayuda a detectarlo.

### 2.3 Pestaña `Icons`

Gestión completa de iconos personalizables.

#### Pack activo

- Fila superior con selector de pack (mismo desplegable existente) y botones:
  - **New pack** (crea un pack de usuario vacío/editable).
  - **Import pack…** (directorio/ZIP/tar compatible con `rgui-iconc import`).
  - **Delete pack** (solo packs de usuario; nunca los incluidos).
- El pack activo puede ser Native o cualquier pack instalado.

#### Galería de roles

- Cuadrícula de 5 columnas (`~96×108 px` por tile, separación 10 px) con un
  tile por rol personalizable, en este orden:
  - **Carpeta**: `folder`.
  - **Archivos (13)**: `file-archive`, `file-code`, `file-config`, `file-doc`,
    `file-docx`, `file-generic`, `file-pdf`, `file-ppt`, `file-pptx`,
    `file-txt`, `file-xls`, `file-xlsx`, `image-x-generic`.
  - **Lugares (10)**: `user-home`, `user-desktop`, `folder-documents`,
    `folder-downloads`, `folder-pictures`, `folder-music`, `folder-videos`,
    `user-trash`, `computer`, `drive-harddisk`.
- Cada tile muestra la vista previa real del icono efectivo (pack activo o
  fallback nativo), el nombre del rol truncado y un punto/insignia si el icono
  es custom (no nativo).
- El **último tile es `+`**, con borde discontinuo y etiqueta “Add SVG”.
- Debajo de la galería aparece el panel del rol seleccionado.

#### Tile `+` — importar SVG

Al pulsar `+` (o arrastrar/soltar uno o varios `.svg` sobre la galería):

1. Se abre un diálogo interno dentro del modal con:
   - Campo de ruta del archivo (editable, con soporte de pegar).
   - Botón **Browse…** si hay diálogo nativo disponible; si no, se usa el campo
     de ruta.
   - Nombre de pack destino (por defecto el pack activo si es de usuario; si es
     Native/bundled se crea/selecciona automáticamente `Custom`).
   - Rol destino: se deduce del nombre del archivo (`folder.svg`,
     `file-pdf.svg`, `user-trash.svg`, `folder-downloads.svg`, etc.); si no
     coincide, se muestra un desplegable de roles obligatorio.
   - Casilla **“Use theme text color (tint)”**.
   - Botón **Import** y **Cancel**.
2. Validación en el momento:
   - Tamaño máximo por SVG: 256 KiB (límite del compilador).
   - Máximo de iconos por pack: `rgui_icons::MAX_ICONS`.
   - El SVG se compila con `rgui_iconc::compile_with_color`/`compile_pack`;
     si usa elementos no soportados se muestra el error en el diálogo y no se
     modifica nada.
3. Al importar con éxito:
   - El SVG fuente se guarda en el directorio de fuentes del pack de usuario.
   - Se recompila el `.rpack` completo del pack (con metadatos y licencia
     existentes o `Unspecified`/licencia de usuario al crear uno nuevo).
   - Se instala/actualiza de forma atómica y se recarga la selección actual.
   - La galería y la lista de iconos se refrescan; el estado temporal de
     compilación se libera.
4. Varios archivos: se procesan uno por uno; al final se informa cuántos se
   importaron y cuáles fallaron, sin abortar los válidos.

#### Editor de un icono

Clic en un tile existente selecciona el rol y muestra el panel de edición:

- Vista previa grande (`96 px`) y nombre del rol.
- **Replace SVG…**: abre el mismo flujo del `+` fijado a ese rol.
- **Color**:
  - `Original` (colores del SVG).
  - `Theme text color` (tint: todo el icono toma el color de texto del tema).
  - `Single color…` (picker visual reutilizado de `Colors`; se aplica a todas
    las formas opacas).
  - `Map colors…`: lista de colores únicos del SVG fuente (máx. 16) y para cada
    uno un destino: color fijo o rol del tema (`accent`, `text`, `folder`, …).
- **Geometrize**: simplifica el SVG fuente, muestra vista previa antes/después
  y permite aplicar o cancelar. El SVG geometrizado reemplaza al fuente del rol
  en el pack editable.
- **Restore native**: elimina el override del rol (si el pack queda vacío puede
  eliminarse o mantenerse vacío; el dibujo vuelve al nativo).
- Mientras se edita, el SVG fuente se lee a disco, se recompila y se libera;
  nunca se guarda en RAM de forma permanente.
- Los packs incluidos (RFiles, Bootstrap) son de solo lectura: editar un icono
  suyo ofrece **Duplicate to Custom** automáticamente (copia el SVG fuente si
  está disponible; si no, parte de su geometría compilada o pide un SVG).

#### Aplicar geometrizados a iconos nativos

- Botón **“Geometrize native set…”** en la pestaña `Icons`:
  - Genera el set geometrizado completo a partir de los SVG fuente de los
    iconos nativos (sección 4).
  - Muestra progreso/confirmación y lo instala como pack `Geometrized`.
  - Selecciona `Geometrized` como pack activo; desde ese momento sustituye a
    los iconos nativos.
- **Restore Native** en el selector de pack revierte al dibujo nativo original.

## 3. Persistencia y modelo de datos

### Colores

- Archivo: `$XDG_CONFIG_HOME/rfiles/colors` (fallback `~/.config/rfiles/colors`).
- Formato: una línea `rol=#RRGGBB` por rol modificado; sin secciones ni JSON.
- Lectura al arrancar: parser de líneas acotado (máx. 4 KiB, 64 líneas), sin
  asignaciones persistentes; los valores se aplican al `Palette` activo.
- Escritura atómica: `colors.tmp.<pid>` + `rename`.

### Packs de usuario y fuentes

- Packs instalados: mismo directorio y formato que hoy
  (`$XDG_DATA_HOME/rgui/icon-packs/<Nombre>/` con `icons.rpack`,
  `manifest.json`, `licenses/LICENSE`).
- Fuentes editables del usuario: `$XDG_CONFIG_HOME/rfiles/icon-sources/<Nombre>/`:
  - `roles/<rol>.svg` para cada icono custom.
  - `overrides` (texto fijo, máx. 8 KiB): por rol, `tint=foreground`,
    `color=#RRGGBB` o pares `map=#origen>#destino`.
  - `meta` (texto fijo): título y licencia si el pack es nuevo.
- El pack incluido `Geometrized` se embebe en el binario como los actuales y se
  instala/refresca al arrancar.
- Al eliminar un pack de usuario se borran también sus fuentes; la eliminación
  sigue negándose si hay archivos inesperados.

### Preferencias

- Tema activo y pack de iconos activo: sin cambios (`rfiles/theme`,
  `rfiles/icon_pack`).
- Nada más se guarda en RAM entre cierres del modal.

## 4. Generación de SVG geometrizados

### Comando

Nuevo subcomando del compilador nativo:

```sh
rgui-iconc geometrize ENTRADA -o SALIDA [--threshold 0.4]
  [--quantize 0.5] [--max-nodes 64] [--flat-colors] [--tint #rrggbb]
```

- `ENTRADA`: archivo SVG o directorio; `SALIDA`: archivo o directorio.
- Solo acepta el subconjunto SVG que el compilador ya entiende (ampliado según
  sección 5). Entradas no soportadas devuelven error claro.
- Determinista: misma entrada + opciones ⇒ bytes idénticos.

### Algoritmo

1. Compilar el SVG de entrada a primitivas/segmentos (`IconOp`/`SvgIcon`).
2. Normalizar coordenadas al `viewBox` original (se conserva).
3. **Colores**: con `--flat-colors` o `--tint`, sustituir `currentColor` o
   colores fijos por un único color; colores con alpha se conservan si no hay
   aplanado. Máximo 16 colores únicos.
4. **Simplificación de polilíneas**: Ramer–Douglas–Peucker con `threshold`
   (en unidades del viewBox, por defecto `0.4`), protegiendo esquinas cerradas
   (`Z`) y extremos de curvas.
5. **Ajuste geométrico**:
   - Segmentos casi horizontales/verticales se ajustan a `H`/`V`.
   - Polígonos cerrados con 4 lados alineados se emiten como `rect` (o `path`
     con `M/L/Z` si hay transformación no axis-aligned).
   - Polilíneas cerradas de 8–32 nodos con radio casi constante se convierten
     en `circle` cuando la desviación es menor que `threshold`.
   - Resto: `path` con solo `M`, `L`, `H`, `V`, `Z`.
6. **Cuantización**: coordenadas a múltiplos de `quantize` (por defecto `0.5`),
   eliminando nodos duplicados consecutivos.
7. **Límites**: `max-nodes` por forma y `MAX_SEGMENTS`/`MAX_SHAPES` del
   compilador; si se excede, se aumenta la simplificación hasta cumplir o se
   devuelve error acotado.
8. **Salida**: SVG mínimo con `xmlns`, `viewBox` original y solo elementos
   `path`/`rect`/`circle` con atributos `d`/`x`/`y`/`width`/`height`/`rx`/`ry`/
   `cx`/`cy`/`r`/`fill`/`stroke`/`stroke-width`/`fill-opacity`/`transform`
   (subset estricto del compilador). Sin metadata, comentarios, `<style>` ni
   elementos vacíos.

### Set incluido

- `themes/geometrized-icons/`: 24 SVG geometrizados generados a partir de los
  SVG normales de `themes/rfiles-icons/` (o `assets/icons/` para los roles que
  falten), mediante una tarea documentada con el comando exacto.
- `themes/geometrized.rpack`: compilado con `rgui-iconc compile`, licencia MIT,
  `--tint` si el set es monocromo o colores planos si conserva color.
- Una prueba comprueba que cada SVG de `themes/geometrized-icons/` compila y
  que el `.rpack` corresponde al set (mismo número de iconos).

## 5. Ampliación del compilador SVG (solo importación/edición)

El compilador compartido `vendor/rgui-iconc` gana soporte acotado para SVG
comunes de usuarios, sin convertirse en un renderizador SVG completo:

- Elementos nuevos: `line`, `polyline`, `polygon`, `ellipse`.
- Atributos nuevos: `stroke-opacity`, `stroke-linecap`, `stroke-linejoin`,
  `fill-opacity` ya existente, `style` básico con declaraciones
  `fill`/`stroke`/`stroke-width`/`opacity` (parser de lista fija, sin CSS
  general).
- Colores: `#rgb`, `#rrggbb`, `rgb(r,g,b)`, `none`, `currentColor` y nombres
  básicos de 16 colores; gradientes/imágenes/texto siguen rechazándose con
  error explícito.
- `transform` admite lo ya soportado (`matrix`, `translate`, `scale`,
  `rotate`); `skewX/skewY` pueden rechazarse o añadirse si es trivial.
- Límites intactos: 256 KiB de SVG, 4096 formas, 8192 segmentos; todo valor
  numérico debe ser finito.
- El render en runtime sigue sin tocar SVG: todo se compila en import/edición.

## 6. Comandos Vim equivalentes (opcionales)

Se mantienen como atajos a la misma lógica de la UI:

- `:icons` / `:icons list` / `:icons info` / `:icons reload` / `:icons reset`:
  sin cambios.
- `:icons use NOMBRE`, `:icons remove NOMBRE`: sin cambios.
- `:icons import RUTA [--as NOMBRE] [--role ROL] [--tint]`: mismo flujo que el
  `+`/`Import pack`.
- `:icons set ROL RUTA`: reemplaza un rol en el pack de usuario activo.
- `:icons geometrize [ROL|--all]`: geometriza el rol o el set nativo.
- `:colors set ROL #RRGGBB`, `:colors reset`, `:colors list`: equivalentes al
  editor visual.

Los errores se muestran en la barra de estado y, en diálogos de Settings, dentro
del propio diálogo.

## 7. Arquitectura de código prevista

- `src/theme/mod.rs`: `Theme::palette()` aplica overrides de usuario; tipo
  `ThemeOverrides` de tamaño fijo (`[Option<Color>; 22]` o bitmask + colores).
- `src/theme/colors.rs` (nuevo): parser/escritor de `colors`, validación de
  roles y hex, tests de roundtrip y fallback.
- `src/theme/mod.rs`/`palette`: helper para enumerar roles y leer/escribir por
  índice.
- `src/settings/mod.rs`: `SettingsSection::Appearance` (etiqueta “Themes”) con
  campo `theme_tab: ThemeTab { Themes, Colors, Icons }`,
  `theme_tab_scroll`, y estado del editor:
  - `color_editor: Option<ColorEditor>` (rol seleccionado, HSV/RGB, hex, drag).
  - `icon_editor: Option<IconEditor>` (rol seleccionado, pack, diálogo import,
    mapeo de colores).
  - `icon_gallery: Arc<Vec<IconRole>>` o estático; previews sin asignaciones por
    frame.
- `src/settings/colors.rs` y `src/settings/icons.rs` (nuevos): geometría
  (rects de pestañas, tiles, sliders, swatches) e hit-testing puro.
- `src/paint/settings_modal.rs` + `src/paint/settings_sections.rs` (o nuevos
  `settings_colors.rs`/`settings_icons.rs`): dibujo de pestañas, galería,
  picker y diálogos.
- `src/settings/click.rs`, `keys.rs`: clics, drag de sliders/SV, teclado
  (hex, tab, flechas, Esc) y scroll independiente por pestaña.
- `src/custom_icons.rs` (nuevo): packs de usuario, fuentes en disco, compilación
  con `rgui-iconc` en import/edición, recarga atómica, mapa rol→archivo,
  recolor/reemplazo.
- `src/external_icons.rs`: extraer mapeos de roles para que la galería y el
  render usen la misma tabla; añadir consulta de icono efectivo para previews y
  recarga tras edición.
- `src/bundled_pack.rs`: añadir el pack embebido `Geometrized` (si se decide
  embeberlo; si no, se genera bajo demanda desde `themes/geometrized.rpack` o
  se instala con el CLI).
- `vendor/rgui-iconc/src/compiler.rs` y `svg.rs`: ampliación SVG + subcomando
  `geometrize` en `main.rs` y función pública `geometrize_svg` en la librería.
- `themes/geometrized-icons/` + `themes/geometrized.rpack`: artefactos
  generados y documentados.

## 8. Memoria y rendimiento

- Arranque: lectura de `theme`, `icon_pack` y `colors` (≤4 KiB) una vez; sin
  heap persistente adicional salvo el `Palette` activo y los packs instalados
  que ya se leían.
- Render: la galería dibuja como máximo 25 tiles usando geometría estática o
  `PreparedIcon` ya preparado; sin leer SVG ni asignar `String` por frame
  (etiquetas de rol estáticas, truncado en el painter).
- Edición: leer SVG + compilar + escribir `.rpack` es temporal; se sueltan los
  buffers al terminar. Si se edita un pack grande, solo se recompilan los SVG
  fuente del usuario, no los packs incluidos.
- Sin hilos, procesos ni fuentes adicionales durante el render. La importación
  puede ejecutarse de forma síncrona acotada por los límites del compilador; si
  el equipo considera que un pack grande bloquea la UI, se puede posponer a un
  worker único existente sin cambiar el formato.
- Criterio de aceptación: RSS en reposo tras la implementación dentro del
  margen de variación de la línea base (~2,8 MiB RSS en Linux) y sin aumento
  medible atribuible a SVG o estado de edición.

## 9. Errores y casos límite

- SVG inválido, demasiado grande, con elementos no soportados o sin geometría:
  error claro junto al diálogo; no se toca el pack.
- Nombre de pack inválido (`../`, vacío, >128 bytes, separadores): rechazado.
- Escritura fallida de `colors` o del pack: la UI aplica el cambio en memoria y
  muestra el error en la barra de estado; al reiniciar se recupera lo último
  guardado válido.
- Overrides de color con roles desconocidos o hex inválido: se ignoran sin
  romper el arranque.
- Editar un rol de un pack de solo lectura: se copia automáticamente a `Custom`
  o se pide confirmación; nunca se modifica el pack incluido.
- Falta de espacio/permisos en `$XDG_CONFIG_HOME` o `$XDG_DATA_HOME`: mensaje
  de error, sin dejar temporales huérfanos (limpieza como en `install_at`).
- Modal demasiado pequeño: la galería y el editor se recorren con el scroll
  existente; los controles nunca se salen del clip del contenido.
- Cambio de tema con overrides activos: se conservan los overrides; si un
  override coincide con el color del nuevo tema se elimina del archivo.

## 10. Pruebas y aceptación

### Unitarias

- Parser/escritor de `colors`: roundtrip, líneas inválidas, límite de tamaño,
  roles válidos, fallback.
- `Palette` con overrides: cada rol se sustituye solo a sí mismo; reset y
  cambio de tema base.
- Geometrizador: SVG simples (rect/círculo/polígono), determinismo byte a byte,
  simplificación respeta umbral, límites de nodos, rechazo de entradas no
  soportadas; los SVG generados compilan con `compile_with`.
- Compilador ampliado: `line`/`polyline`/`polygon`/`ellipse`/`style` básico,
  rechazo de `<script>`, `<image>`, gradientes y entidades.
- Packs de usuario: importar SVG, reemplazar rol, recolorear, geometrizar,
  restaurar nativo, borrar pack, nombres inseguros, atomicidad y limpieza.

### UI / geometría

- Rectángulos de pestañas, tiles de galería, `+`, sliders, swatches y diálogos
  caben en el modal y hacen hit-test con el scroll correcto.
- `Esc` cierra primero el diálogo interno; clic fuera de Settings cierra todo.
- Scroll independiente de `Themes`, `Colors` e `Icons`.
- Teclado: edición de hex, flechas en sliders/galería, Tab entre controles.

### Integración y rendimiento

- `cargo test --features wayland` y `cargo test --features x11`.
- Prueba de que el arranque no abre/lee SVG fuente fuera de edición.
- Medición de RSS en reposo antes/después y comprobación de que no aparecen
  hilos ni descriptores extra.

## 11. Documentación a actualizar

- `docs/customization-spec.md` (este documento).
- `docs/themes-spec.md`: ya no está “fuera de alcance” el editor visual ni los
  colores en runtime; referenciar esta spec.
- `docs/icon-themes.md`: importación desde Settings, galería, edición,
  geometrizado y pack `Geometrized`.
- `README.md`: mención breve de personalización visual en Settings.

## 12. Fuera de alcance

- Edición de la disposición/geometría de la UI (tamaños de panel, iconos de la
  barra de herramientas, logo).
- Importar temas FreeDesktop completos con herencia más allá de lo que ya
  soporta `rgui-iconc import`.
- Sincronización en vivo entre ventanas abiertas (se mantiene el
  comportamiento actual: la ventana nueva lee la preferencia guardada).
- Temas animados, gradientes o SVG animados en runtime.
- Descarga automática de packs desde Internet.

## 13. Diferencias de la implementación actual

- La pestaña Colors tiene muestras, controles HSV y RGB, hex editable y vista
  previa en vivo.
- Icons usa un campo de ruta editable (se puede pegar) en vez de un Browse
  nativo. El importador de packs pide por separado ruta de tema y licencia.
  Los packs vacíos se preparan en `icon-sources` y aparecen en el selector solo
  tras importar su primer icono.
- **Map colors** recorre los colores del SVG fuente con clic y permite escribir
  un destino `#RRGGBB` o uno de los 22 nombres de rol; todavía no muestra los
  16 mapeos simultáneamente. El geometrizador de un rol se aplica directamente
  sin diálogo de comparación antes/después. El set `Geometrized` sí se selecciona
  de inmediato y puede revertirse a Native.
- Los packs RFiles y Geometrized pueden copiar su SVG a Custom antes de editar
  mientras exista el checkout fuente. En instalaciones sin esos archivos
  se debe aportar un SVG con Replace SVG.
  Bootstrap no incluye los 2051 SVG originales en el binario: Replace SVG
  permite editar el rol con una fuente aportada por el usuario.
- La publicación inicial de un pack utiliza `install_at` (directorio de staging);
  las revisiones sustituyen `icons.rpack` mediante temporal y `rename`. Los
  metadatos y fuentes del usuario se guardan por separado, sin SVG persistente
  en memoria ni parser SVG/JSON durante el render.
- Medición orientativa en un socket Wayland local (tres muestras, builds release,
  configuración y datos vacíos, sin abrir Settings): binario instalado previo
  `8208–8216 KiB` RSS; binario modificado `8328–8332 KiB` RSS; ambos con un hilo
  y 11 descriptores. La muestra compara con el binario instalado, no con un
  build del mismo commit anterior, y no sustituye un perfilado estadístico.
