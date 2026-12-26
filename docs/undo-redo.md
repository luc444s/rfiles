# rfiles — Deshacer / rehacer

Estado: implementado en rfiles v1.4.

## Atajos

- `Ctrl+Z`: deshacer la última operación completada.
- `Ctrl+Y` o `Ctrl+Shift+Z`: rehacer.

## Alcance

Cada tarea completada con éxito en el worker deja una entrada en la pila de
deshacer; la pila de rehacer se limpia al realizar una operación nueva. Las
operaciones de historial también se ejecutan en el worker y no bloquean la UI.

Operaciones cubiertas:

- **New Folder**: deshacer elimina la carpeta solo si sigue vacía; rehacer la
  vuelve a crear.
- **Rename**: deshacer renombra de vuelta; rehacer reaplica.
- **Move / Copy** (arrastre interno, pegar, diálogos o drop externo):
  - mover: deshacer devuelve cada elemento a su ruta original;
  - copiar: deshacer valida una instantánea recursiva del destino (nombres,
    tipos, tamaños, permisos, mtimes y enlaces simbólicos). Si el destino fue
    modificado o contiene archivos nuevos, no se elimina: se pide confirmación
    explícita (`Delete Anyway` / `Cancel`) antes de borrar.
- **Move to Trash**: deshacer restaura desde la papelera a la ruta original y
  elimina el `.trashinfo`; rehacer recrea ambos. Si el archivo está en otra
  partición se usa la papelera del volumen (`.Trash/$uid` si es válida o
  `.Trash-$uid`), con `Path` relativo al punto de montaje.
- **Compress**: deshacer elimina el archivo creado; rehacer vuelve a ejecutar
  `tar` con los mismos nombres.

## Límites y seguridad

- Las colisiones de destino fallan de forma segura: renombrar usa
  `renameat2(RENAME_NOREPLACE)` en Linux y copiar crea archivos con
  `O_CREAT|O_EXCL` / directorios con `create_dir` / enlaces con `symlink`, de
  modo que una carrera con otro proceso no sobrescribe el destino. En
  sistemas de archivos que no admiten `RENAME_NOREPLACE` hay un fallback
  conservador con comprobación previa.
- Si el usuario modifica o elimina manualmente el resultado antes de deshacer
  (por ejemplo, borra una copia o llena una carpeta nueva), la operación puede
  fallar y la pila conserva la entrada para reintentar.
- No hay historial persistente entre sesiones ni límite configurable de
  entradas; `Compress` depende de `tar` y de que los archivos originales sigan
  existiendo para rehacer.
- Un **move hacia otra ventana o aplicación externa** no entra en el
  historial local: el destino puede estar en otra ruta desconocida; el origen
  solo elimina lo que quede tras `dnd_finished`.
