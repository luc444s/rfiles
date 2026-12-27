# Selector de archivos para navegadores (xdg-desktop-portal)

`rfiles` puede actuar como backend `org.freedesktop.impl.portal.FileChooser`
para que Firefox, Chromium y otras aplicaciones que usan
`xdg-desktop-portal` abran la ventana compacta de `rfiles` al subir un
archivo (`<input type="file">`), al guardar/exportar con «Guardar como» o al
elegir carpeta mediante el portal.

## Uso manual (sin portal)

```sh
rfiles --picker --output resultado.uri [--multiple] [--directory] \
        [--save [--name NOMBRE]] \
        [--title "Subir archivo"] [--accept-label Subir] [DIRECTORIO]
```

La ventana abre en modo de selección compacta: no permite renombrar, borrar,
mover ni arrastrar archivos. Con doble clic o `Enter` sobre un archivo se
acepta la selección; en modo carpeta (`--directory`) se entra en las carpetas
con doble clic y el botón confirma la carpeta seleccionada (o la carpeta
actual si no hay selección). Los botones **Cancel** y la acción principal
están siempre visibles en la barra inferior. Al aceptar escribe una lista
`file://...` (`text/uri-list`) en `--output` y sale con código 0; al cancelar
sale con código 1.

Con `--save` la barra inferior muestra un campo de nombre editable con
`--name` como valor inicial (por defecto `Untitled`) y el botón **Save**. Se
puede navegar a otra carpeta y editar el nombre con teclado o ratón; al
aceptar se devuelve la URI del archivo nuevo sin crearlo ni sobrescribir uno
existente. Si el nombre ya existe se muestra un error y no se acepta.

## Integración con xdg-desktop-portal

El binario incluye el servicio D-Bus mínimo:

```sh
rfiles --portal
```

Instala el servicio, el descriptor `.portal` y la preferencia de Firefox:

```sh
scripts/install-portal.sh /ruta/a/rfiles
```

Como root instala en `/usr/share/xdg-desktop-portal/portals/`,
`/usr/share/dbus-1/services/` y `/etc/xdg-desktop-portal/portals.conf`; como
usuario normal instala en `~/.local/share` y `~/.config`. También añade
`widget.use-xdg-desktop-portal.file-picker = 1` a `user.js` de cada perfil de
Firefox detectado. Después hay que reiniciar `xdg-desktop-portal` (o cerrar
sesión) y reiniciar Firefox.

Para desinstalarlo:

```sh
scripts/uninstall-portal.sh
```

Notas:

- El servicio implementa `OpenFile`, `SaveFile` y `SaveFiles`. En guardado se
  respetan `current_name`, `current_folder` y `current_file` cuando el
  frontend del portal los envía.
- `rfiles` no necesita D-Bus en tiempo de ejecución para su uso normal; el
  protocolo D-Bus se implementa en Rust dentro del binario, sin dependencias
  nuevas.
- Si el servicio se activa desde el bus de sesión sin `WAYLAND_DISPLAY` en su
  entorno, busca el socket `wayland-*` en `XDG_RUNTIME_DIR` o `/run/user/UID`.
- El selector usa `app_id`/`wmClass` propio (`org.rgui.filepicker`). El instalador
  añade una excepción `mode: "float"` en la configuración de la extensión
  GNOME Forge si existe, para que no lo tile a media pantalla y lo mantenga
  centrado como ventana flotante.
