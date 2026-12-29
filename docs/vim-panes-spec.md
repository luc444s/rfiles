# rfiles — modo Vim híbrido y paneles (especificación y estado)

## Contrato

El modo convencional permanece intacto por defecto. En **Settings → View & Keyboard
→ Vim OFF/ON** se activa y guarda el modo híbrido sin reiniciar. Como alternativa,
`RFILES_VIM=hybrid` o `RFILES_VIM=1` lo activa explícitamente al iniciar
(`RFILES_VIM=off` lo desactiva y prevalece sobre la preferencia guardada).
Los atajos clásicos (`Ctrl+C/X/V/A/Z/Y/F/T/N`, F2, F5, Delete,
Alt+flechas y flechas de navegación) tienen prioridad, incluso en modo Vim.
Un campo de texto, cuadro de diálogo o búsqueda con foco tiene prioridad
sobre el parser modal. No se inicia ningún proceso ni hilo para procesar
teclas. Los movimientos no recorren de nuevo el directorio.

Estado comprobable en esta entrega: parser de `gg`, `G`, `N G`, `N j/k`,
`yy`, `dd`, `N yy/dd`, `p`, `h`, `j`, `k`, `l` (en lista abre,
en cuadrícula se desplaza), `Enter`, `Backspace`, `r` (renombrar), `u`,
`gl`, `gi`, `gt`, `gT`, `N gt`, `g.`, `/`, `v`, `V`, `Space`,
`Ctrl+D`, `Ctrl+U` y Escape. `G`, `gg`, `N G`, `Ctrl+D` y `Ctrl+U`
extienden la selección en modo visual. `V` todavía usa selección
consecutiva, no filas completas.
La barra `:` interpreta `cd`, `home`, `root`, `pwd`, `refresh`, `reload`,
`mkdir`, `touch`, `rename`, `copy`, `move`, `trash`, `open`, `properties`,
`tabnew`, `tabclose`, `tabonly`, `tabnext`, `tabprevious`, `tabfirst`,
`tablast`, `set vim|novim|list|grid|hidden|nohidden` y `terminal`.
`terminal` lanza el emulador elegido en **Settings → Default Apps →
Terminal** (guardado en `~/.config/rfiles/terminal`), con fallback a
`TERMINAL` o al terminal predeterminado de la plataforma, tras un
comando explícito; no crea procesos de fondo para el modo Vim. El editor de comandos
hereda la tabla de teclas evdev existente y todavía no admite entrada
Unicode arbitraria ni autocompletado.
Las operaciones
delegan en las acciones actuales; `yy/dd` con prefijo seleccionan primero
el rango si no había una multiselección. Esta versión no introduce
un segundo portapapeles ni una implementación de borrado permanente.
`Ctrl+w` todavía conserva el cierre clásico de pestaña en ambos modos;
no se reserva como prefijo hasta existir paneles reales.

## Integración pendiente (NO implementada)

1. **Configuración y modos.** Ya existe una preferencia mínima
   `~/.config/rfiles/vim` (`hybrid` u `off`), modificable con `:set`.
   Ampliarla con `keymap=hybrid|strict` y tablas configurables,
   comprobando conflictos. Completar VISUAL LINE y añadir
   VISUAL BLOCK, INSERT y SEARCH. Al cambiar el foco
   o pestaña, cancelar prefijos; preservar el foco del editor existente.
   Ya hay un indicador pequeño en la barra de estado para modo, conteo y
   secuencia pendiente; ampliar su cobertura sin activar atajos inexistentes.
2. **Movimientos y selecciones.** Añadir `0/$/^`, H/M/L, z*, saltos f/F
y búsquedas locales sobre `entries`
   (`Arc<Vec<Entry>>`). Identificar selecciones persistentes por ruta al
   recibir actualizaciones asíncronas, no únicamente por índice; VISUAL
   BLOCK debe recalcular columnas con `view::grid_columns` tras resize.
3. **Comandos y operaciones.** Completar el intérprete `:` sin shell:
   el parser actual acepta rutas Unicode y entrecomilladas una vez
   recibidas como texto, pero la entrada de teclado se limita al
   mapeo evdev ya usado por los campos inline. Añadir entrada Unicode,
   historial persistente si interesa y autocompletado (el historial en
   memoria ya funciona con flechas). Invocar `Files` y
   `fs::worker` para archivos; `search.rs` para rsearch. Usar exclusivamente
   el historial reversible ya existente; confirmar siempre borrado
   permanente. Evitar colisión entre `Ctrl+v/y/f` clásicos y las variantes
   strict, entre `Ctrl+w` clásico y prefijo de panel, y entre dígitos de
   prefijo y cambio de vista.
4. **Paneles.** `Files` guarda actualmente una sola vista activa;
   `TabView` guarda `Arc<Vec<Entry>>`, navegación, selección y scroll.
   Antes de habilitar `:split` hay que mover la vista activa a un `PaneView`
   independiente por hoja de árbol `Layout::{Pane,Split}`. Cada tab
   poseerá su árbol; cada hoja guardará carpeta, historial, selección,
   scroll, vista, orden, zoom y búsqueda. Los trabajadores asíncronos
   tendrán que identificar hoja y generación de carga: resultados
   antiguos no deben escribirse en otra hoja. Pintura, hit-testing,
   scrollbars, ratón y redimensionamiento deben utilizar el rectángulo
   de la hoja; renderizador, fuentes, caché de iconos y operaciones siguen
   compartidos. No crear superficies ni ventanas por panel.
5. **Atajos de panel y pestaña.** Solo después de (4), añadir `Ctrl+w`
   con subcomandos y `:split/:vsplit/:close/:only`, manteniendo mínimos
   geométricos y colapsando el árbol al cerrar. `Ctrl+w` sigue cerrando
   pestañas en modo convencional; en híbrido solo podrá reservarse para
   paneles cuando exista el gestor. Añadir los demás comandos de pestañas,
   registros compartidos y rutas especiales mediante `places`, nunca
   nombres de carpetas ingleses codificados.

## Verificación requerida antes de dar la función por completa

Probar parser y aritmética con directorios vacíos, filas parciales y
prefijos saturados; pestañas y selección ante cambios de disco; paneles
1/2/4/8 y splits recursivos; mouse y teclado; Wayland, X11 y Win32.
Registrar RSS, PSS, pico, hilos, CPU ociosa, latencia y binario release
en una sesión gráfica real antes/después con el mismo directorio y
resolución. Ninguna cifra histórica equivale a una medición A/B de
esta implementación.
