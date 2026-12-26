# Búsqueda nativa (`rsearch`)

Búsqueda fuzzy recursiva ligera en Rust nativo, sin dependencias externas
nuevas, sin Tokio, sin daemons y sin procesos externos (`fzf`, `find`, etc.).
El buscador está integrado en la barra superior, inmediatamente a la derecha de
la barra de directorios: `Ctrl+F` abre/enfoca la búsqueda y `Esc` la cierra.
El campo se adapta al ancho de la ventana: es compacto cerrado, se expande al
buscar y deja espacio a la barra de ruta y a los controles en ventanas
estrechas.

## Motor reutilizable

El motor vive en `src/rsearch/` y se exporta también como biblioteca
(`rfiles::rsearch`):

- `rsearch::fuzzy::FuzzyMatcher`: algoritmo fuzzy original de Roxi, con
  máscaras ASCII de 64 bits, buffers reutilizables para la programación
  dinámica, ruta ASCII rápida, compatibilidad Unicode, puntuación determinista
  y **cero asignaciones por candidato**. `match_indices` se usa solo al pintar
  las filas visibles.
- `rsearch::SearchEngine`: resultados ordenados compactos (`Ranked { index,
  score }`), filtrado incremental cuando la nueva consulta es una extensión de
  la anterior (solo se repuntúan las coincidencias previas), ordenamiento
  parcial de los `512` mejores manteniendo todas las coincidencias y variantes
  cancelables con `AtomicBool`.
- `rsearch::corpus::RecursiveCorpus`: recorrido iterativo de disco, sin leer
  metadatos. Las rutas relativas crudas viven en un arena de bloques de 1 MiB
  y cada entrada ocupa 8 bytes (offset `u32`, longitud `u16`, flags `u16`); el
  texto lossy solo se guarda aparte para nombres no UTF-8. No sigue enlaces
  simbólicos a directorios para evitar ciclos.
- `rsearch::worker`: como máximo un hilo de trabajo activo, creado bajo
  demanda y terminado al vaciar la cola. Los trabajos cancelados en cola se
  descartan; si la creación del hilo falla se muestra un error controlado en
  la barra de estado. No hay hilo residente cuando no se busca.
- El arena de rutas comprueba los límites de entrada (`u16`) y de offset
  (`u32`, 4 GiB); en lugar de desbordar devuelve un error de búsqueda
  controlado.
- `rsearch::global::GlobalIndex`: punto de extensión para un futuro índice
  global persistente con `mmap`. En esta fase no se crea ni mantiene ningún
  índice global en disco; la interfaz ya permite enchufar un proveedor de
  candidatos de solo lectura sin cambiar el motor ni la UI.

## Comportamiento: directorio actual y búsqueda recursiva al escribir

Al abrir el buscador con la consulta vacía se muestra exactamente el contenido
del directorio actual, sin lanzar ningún recorrido de disco. En cuanto se
escribe la primera letra empieza la búsqueda recursiva en la carpeta actual y
todos sus subdirectorios, en un hilo de trabajo de vida corta. El corpus vive
en `Arc` y se filtra mediante índices compactos; los cambios de consulta solo
repuntúan el corpus (o un subconjunto si la consulta se extiende). Si se borra
toda la consulta se cancela el trabajo, se libera el corpus y se vuelve a
mostrar el contenido del directorio actual. No existe selector ni elección de
modo local/recursivo. La barra de estado muestra el número de resultados.

La arquitectura global futura queda como punto de extensión mediante
`GlobalIndex`; la indexación global permanente está fuera del alcance de esta
primera fase.

## Interfaz y acciones

- Resultados actualizados mientras se escribe; resaltado de los caracteres
  coincidentes solo en las filas visibles.
- Se pintan exclusivamente las filas visibles del viewport.
- `↑/↓`, `PageUp/PageDown`, `Home/End`, `Espacio` y `Shift` para navegar y
  seleccionar; `Enter` abre; `Ctrl+C/X/V` copia, corta y pega; `F2` renombra;
  `Delete` mueve a la papelera; `Shift+F10`/Menú abre el menú contextual.
- Arrastrar y soltar, pegar y los diálogos de mover/copiar funcionan sobre las
  rutas encontradas; los metadatos de resultados recursivos se consultan solo
  bajo demanda. No se generan miniaturas.
- Temas existentes (colores semánticos) y `paint_regions` se reutilizan; abrir
  o cerrar la búsqueda no crea superficies Wayland adicionales.
- Al cerrar la búsqueda se cancelan hilos, se liberan corpus, resultados,
  buffers del matcher y el buffer de resaltado, y se restaura la selección y
  el scroll previos de la lista normal.

## Atajos

Ver [shortcuts.md](shortcuts.md). Las mediciones reales están en
[search-benchmarks.md](search-benchmarks.md).
