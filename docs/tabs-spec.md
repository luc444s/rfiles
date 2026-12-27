# Pestañas de rfiles

## Referencia

`/root/Downloads/projects-light.webp` muestra una franja de pestañas encima
de la barra de navegación, con título de carpeta, cierre y botón `+`. Solo
se usa como referencia de interacción y jerarquía visual: rfiles conserva su
tema, iconografía y backend Wayland propios. No se incorpora la imagen al
repositorio.

## Comportamiento

- La ventana comienza con una pestaña. `+`, «New Tab» en el menú de fondo y Ctrl+T abren otra en la carpeta
  actual; clic en pestaña o Ctrl+Tab cambia a la siguiente; Ctrl+Shift+Tab a
  la anterior. `×` y Ctrl+W cierran la activa; la última cierra la ventana.
- Cada pestaña guarda carpeta actual, historial Atrás/Adelante, selección,
  posición de scroll y entradas visibles. Al cambiar, se restauran sin
  copiar todo el listado; se puede refrescar bajo demanda. El orden, filtro
  de ocultos, historial Undo/Redo y portapapeles permanecen globales.
- El título deriva únicamente de la ruta real (`OsStr`); una conversión
  lossy es aceptable solo para dibujar, nunca para navegar.
- Las respuestas tardías de exploración no deben reemplazar la pestaña
  visible. Cerrar/alternar pestañas invalida el identificador de carga
  anterior y cancela la búsqueda recursiva activa.
- Máximo 12 pestañas, sin hilo residente, temporizadores ni caché adicional
  fuera de la información ya visible en cada pestaña. Los listados inactivos
  ocupan memoria mientras sus pestañas estén abiertas.
- UI adaptable a anchuras pequeñas: el botón `+` y el control de ventana
  permanecen accesibles; se muestran las pestañas que quepan y la activa
  debe seguir visible.

## Validación y límites

Pruebas unitarias de geometría y estado inicial independiente de las
pestañas. La navegación se almacena al cambiar y se restaura sin convertir
las rutas a texto; un cambio incrementa el identificador de carga para
rechazar resultados obsoletos. El código conserva las APIs públicas
preexistentes de `fs` y no modifica `rGUI` ni `rsearch`.

**Pendiente:** prueba automatizada del clic/cierre/cambio sobre un compositor
Wayland, casos de navegación fallida simultánea y medición de memoria con
varias carpetas grandes abiertas. Las entradas inactivas se conservan
deliberadamente mientras la pestaña exista; máximo 12 pestañas.

**Comprobado localmente:** `cargo test --offline` (62 pruebas), `cargo
check --offline`, `cargo build --offline` y arranque de rfiles en un
compositor Wayland durante tres segundos. El arranque no equivale a una
prueba de interacción manual de las pestañas.
