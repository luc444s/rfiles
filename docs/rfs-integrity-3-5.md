# rfs: integridad de lotes, copias y Undo de compresión

## Contratos de esta iteración

1. Un lote registra cada elemento finalizado (ruta original y final) y el
   primer fallo. La UI debe mostrar el fallo *y* guardar Undo de los éxitos,
   incluso si el último elemento falla. Undo y Redo parciales conservan en
   historial los elementos aún pendientes; no anuncian atomicidad de lote.
   La conservación precisa de Undo/Redo *parciales* es un criterio pendiente.
2. Las copias de archivos y árboles se construyen en un nombre temporal
   exclusivo, en el directorio destino. El nombre definitivo no aparece hasta
   finalizar la copia; `renameat2(RENAME_NOREPLACE)` publica sin reemplazar.
   No limpiar por ruta artefactos que podrían haber sido sustituidos por otro
   proceso. En caso de error, conservar el temporal y comunicar su ruta.
   No afirmar durabilidad ante fallos eléctricos: no hay `sync_all` garantizado.
   Siguen siendo necesarios directorios abiertos y operaciones relativas
   para adversarios que cambian padres o symlinks.
3. Undo de compresión requiere identidad dev/inode, tipo y estado relevante
   (longitud, mtime/ctime nanosegundos). Preferir fail-closed si cambia.
   Los metadatos no son hash del contenido. Para evitar el intervalo
   comprobación-borrado, la eliminación debe hacerse mediante un mecanismo
   que preserve una referencia al objeto, o rechazarla si no se puede
   garantizar frente a procesos externos hostiles. Redo debe renovar el
   estado esperado.

## Pruebas de aceptación

- 100 transferencias, fallo provocado en el elemento 50: 49 éxitos
  registrados, los restantes intactos, Undo de los éxitos disponible.
- Dos copias contra un mismo nombre: una sola publicación, la otra no
  sobrescribe; copiar carpeta dentro de sí misma se rechaza.
- Fuente que cambia durante la copia: conservar origen y no publicar destino
  definitivo (la comparación de metadatos no detecta todos los cambios).
- Archive reemplazado o modificado antes de Undo: no borrar ni alterar.
  Copy → Undo → Redo → Undo y compress → Undo → Redo → Undo.

## Estado comprobado y límites

El worker devuelve Undo para los éxitos de `Transfer` aunque el lote falle.
La UI conserva la entrada y presenta el fallo. Los workers destructivos se
serializan con un mutex global, sin hilo residente, pero **no existe una cola
acotada**: muchas solicitudes pueden crear muchos hilos bloqueados.

Las copias usan staging exclusivo y publican mediante rename sin reemplazo.
Si fallan, conservan el temporal e informan su ruta. Los snapshots de
metadatos no son hashes; no se sincronizan datos ni directorios contra cortes
eléctricos. El origen y los padres aún se resuelven por ruta en algunas fases.

Undo de compresión abre el directorio padre y el archivo sin seguir el enlace
final, comprueba los metadatos del descriptor, lo mueve a una cuarentena 0700
mediante renameat2 relativo a directorios abiertos y vuelve a cotejar antes
de unlinkat. Ante una sustitución intenta devolverlo sin sobrescritura y,
si falla, lo conserva en cuarentena. No garantiza integridad ante otro
proceso con el mismo UID que manipule la cuarentena o modifique el archivo
abierto; metadatos no equivalen a igualdad de contenido.

Las pruebas de integración invocan el worker real en directorios temporales:
100 archivos con fallo en el 50 y Undo de 49; árbol fallido no publicado;
dos copias simultáneas; 100 ciclos Copy/Undo/Redo y 10 ciclos de compresión.
Una prueba adicional modifica la fuente mediante un hook justo antes de la
revalidación y comprueba que no se publique el destino. No se ha probado
E2E la UI Wayland, la desconexión de un volumen ni el fallo eléctrico; tampoco
se ha probado un escritor externo modificando bytes a mitad de `read()`.

Esta implementación solo corre en Linux. La papelera y el cierre completo de
las carreras por ruta son tareas separadas de `rfs-spec.md`. No afirmar
compatibilidad de Windows/macOS. No tocar archivos de usuario en pruebas.
