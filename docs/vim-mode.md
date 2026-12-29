# rfiles — modo Vim híbrido

Estado: **implementado**.

El modo Vim de `rfiles` es híbrido: añade navegación y selección modal sin
perder los atajos clásicos del gestor de archivos. No crea hilos ni procesos
para procesar teclas ni recorre de nuevo el directorio en cada movimiento.

## Activación

- **Settings → View & Keyboard → Vim ON/OFF**. El cambio se guarda al momento.
- Variable de entorno al iniciar:
  - `RFILES_VIM=hybrid` o `RFILES_VIM=1`: activa Vim.
  - `RFILES_VIM=off` o `RFILES_VIM=0`: lo desactiva y tiene prioridad sobre la preferencia guardada.
- Preferencia: `~/.config/rfiles/vim` (`hybrid` u `off`).
- Comandos: `:set vim` y `:set novim`.
- El modo Vim no se aplica dentro del picker del portal ni mientras un campo
  de texto, diálogo, menú o búsqueda tenga el foco.

## Movimientos normales

| Tecla | Acción |
|---|---|
| `h` / `j` / `k` / `l` | Izquierda / abajo / arriba / derecha |
| `N h/j/k/l` | Repite el movimiento `N` veces (máximo 10 000) |
| `gg` | Primer elemento |
| `G` | Último elemento |
| `N G` | Elemento `N` (sin contar desde cero) |
| `Enter` | Abrir el elemento bajo el cursor |
| `Backspace` | Subir al directorio padre |
| `r` | Recargar el directorio |
| `u` | Deshacer |
| `Ctrl+D` / `Ctrl+U` | Media página abajo / arriba |
| `Esc` | Volver a modo normal y cancelar prefijos |

En vista Lista, `h` sube al directorio padre y `l`/`Enter` abren el elemento.
En Cuadrícula y This PC, `h/j/k/l` se mueven por celdas manteniendo el número
de columnas. Las flechas conservan la navegación convencional (y con `Shift`
extienden la selección).

## Selección visual

| Tecla | Acción |
|---|---|
| `v` | Entrar/salir de selección visual |
| `V` | Alternar selección visual por línea (actualmente consecutiva) |
| `h/j/k/l` y flechas | Mover el cursor extendiendo la selección |
| `gg` / `G` / `N G` | Extender la selección hasta el inicio, final o fila `N` |
| `Ctrl+D` / `Ctrl+U` | Extender la selección media página abajo / arriba |
| `Space` | Alternar la selección del elemento actual |
| `Esc` | Volver a modo normal |

La selección visual conserva el ancla al cambiar de dirección. Al cambiar de
directorio, pestaña o abrir un menú/diálogo se cancela el estado visual.

## Operaciones

| Tecla | Acción |
|---|---|
| `yy` | Copiar la selección |
| `dd` | Cortar la selección |
| `N yy` / `N dd` | Seleccionar un rango de `N` elementos y copiarlo/cortarlo |
| `p` | Pegar |
| `D` / `dD` (Shift+D tras `d`) | Mover la selección a la papelera |
| `r` | Renombrar (acción clásica solo si hay un elemento) |
| `/` | Abrir la búsqueda |
| `gl` / `gi` | Vista Lista / Cuadrícula |
| `gt` / `gT` / `N gt` | Pestaña siguiente / anterior / ir a la pestaña `N` |
| `g.` | Recargar |
| `:` | Abrir la barra de comandos |

`yy` y `dd` delegan en las operaciones existentes de rfiles y su historial
Undo/Redo. No hay un portapapeles Vim separado.

## Línea de comandos `:`

Se abre con `Shift+;` (distribución US) o `Shift+.` (distribución española).
`Enter` ejecuta, `Backspace` borra, `Esc` cancela y las flechas arriba/abajo
recorren el historial de la sesión.

Todos los comandos trabajan sobre la **carpeta actual de la pestaña activa**.
Las rutas relativas se resuelven desde ahí y se normalizan `.` y `..`. En la
vista This PC los comandos que necesitan una carpeta real muestran un error.

| Comando | Descripción |
|---|---|
| `:cd [RUTA]` | Cambiar de carpeta. Sin argumento permanece en la actual; `~` va a Home; `-` vuelve atrás; acepta rutas relativas y absolutas |
| `:home` / `:root` | Ir a Home / raíz del sistema |
| `:pwd` | Mostrar la carpeta actual |
| `:refresh` / `:reload` | Recargar el directorio |
| `:mkdir NOMBRE` | Crear una carpeta en la carpeta actual (con Undo/Redo) |
| `:touch NOMBRE` | Crear un archivo vacío sin sobrescribir; admite subrutas relativas a carpetas existentes (con Undo/Redo) |
| `:rename [NOMBRE]` | Renombrar; sin argumento usa la acción clásica sobre la selección |
| `:copy DESTINO` / `:move DESTINO` | Copiar o mover la selección a una ruta relativa/absoluta |
| `:trash` | Mover la selección a la papelera |
| `:open` | Abrir el elemento bajo el cursor |
| `:properties` | Ver propiedades |
| `:tabnew [RUTA]` | Nueva pestaña en la carpeta actual o en `RUTA` |
| `:tabclose` / `:q` / `:quit` | Cerrar la pestaña activa |
| `:tabonly` | Dejar solo la pestaña activa |
| `:tabnext` / `:tabprevious` / `:tabfirst` / `:tablast` | Navegar entre pestañas |
| `:set vim` / `:set novim` | Activar o desactivar Vim |
| `:set list` / `:set grid` | Cambiar la vista |
| `:set hidden` / `:set nohidden` | Mostrar u ocultar archivos ocultos |
| `:terminal` | Abrir el terminal configurado en la carpeta actual |

### Terminal predeterminado

En **Settings → Default Apps → Terminal** se elige un emulador entre las
entradas `.desktop` con categoría `TerminalEmulator`. La elección se guarda en
`~/.config/rfiles/terminal`. `:terminal` lo lanza con `gio launch` usando la
carpeta actual como directorio de trabajo. Si no hay ninguno seleccionado,
usa `$TERMINAL` o `x-terminal-emulator`.

## Teclado y mayúsculas

- **Caps Lock** se recibe del backend (Wayland, X11 y Win32) y se aplica al
  texto introducido, incluidos búsqueda, barra de ruta, edición inline,
  diálogos y comandos `:`.
- Caps Lock y `Shift` se combinan correctamente al escribir letras
  (`Shift+Caps` produce minúsculas) y no alteran atajos ni movimientos `hjkl`.
- La barra de comandos y el indicador de modo usan el color de texto del tema:
  claro sobre temas oscuros y oscuro sobre temas claros. El indicador muestra
  modo (`NORMAL`, `VISUAL`, `VISUAL LINE`, `COMMAND`), conteo pendiente y
  prefijo.

## Prioridad de atajos clásicos

Los atajos convencionales tienen prioridad incluso con Vim activado:
`Ctrl+C/X/V/A/Z/Y/F/T/N/W`, `Ctrl+Shift+N`, `F2`, `F5`, `Delete`,
`Alt+flechas`, `PageUp/PageDown/Home/End` y las flechas de navegación.
`Ctrl+N` enfoca el sidebar de lugares; `Ctrl+T`/`Ctrl+W` gestionan pestañas;
`Ctrl+Z`/`Ctrl+Y` gestionan Undo/Redo.

## Limitaciones conocidas

- `V` usa selección consecutiva; VISUAL LINE por filas completas y VISUAL BLOCK
  están pendientes.
- No hay modo INSERT ni búsqueda modal de Vim; se usan la edición inline y la
  búsqueda propias de rfiles.
- La entrada de comandos está limitada al mapa de teclas evdev; no admite
  Unicode arbitrario ni autocompletado.
- `Ctrl+W` sigue cerrando pestañas; no es prefijo de paneles porque los paneles
  (`:split`, `:vsplit`) todavía no están implementados.
- El sidebar es una lista de lugares con hijos predefinidos, no un árbol
  recursivo de directorios.

Ver también `docs/vim-panes-spec.md` para la especificación funcional y el
trabajo pendiente (paneles, VISUAL BLOCK, movimientos adicionales).
