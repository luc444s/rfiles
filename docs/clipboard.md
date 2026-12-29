# rfiles — Portapapeles entre ventanas

Estado: implementado en rfiles v1.5.

`Ctrl+C` / `Ctrl+X` guardan el portapapeles en
`$XDG_RUNTIME_DIR/rfiles-clipboard` (permisos `0600`, escritura atómica), con
la modalidad (`copy`/`cut`) y una lista `text/uri-list`. Cualquier ventana o
proceso de rfiles lo lee al hacer `Ctrl+V` o *Paste* en el menú contextual,
por lo que **copiar en una ventana y pegar en otra** funciona sin necesidad
de un portapapeles Wayland del sistema.

- Al pegar un `cut` con éxito se limpia el archivo del portapapeles y se
  quita el resaltado de corte.
- Si el portapapeles está vacío o el archivo falta, se muestra
  `Clipboard is empty`.
- El menú contextual (*Cut*/*Copy*/*Paste*) usa el mismo archivo compartido.
- La ventana nueva se abre con *New Window* en el menú del fondo; `Ctrl+N` enfoca el sidebar de lugares.
- El portapapeles no se sincroniza con aplicaciones externas todavía; para
  intercambio con otras apps se usa el drag-and-drop `text/uri-list`.
