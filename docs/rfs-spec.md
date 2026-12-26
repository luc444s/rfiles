# rfs: especificación y estado de implementación

## Alcance y prioridades

El motor deberá ser Rust nativo, sin daemon, Tokio, polling ni cachés residentes.
La seguridad de memoria no equivale a seguridad del sistema de archivos. Una
operación no deberá degradarse a `exists()` + `rename()` cuando falte una
primitiva de publicación sin reemplazo. La GUI Wayland y rsearch quedan fuera
del núcleo. Las rutas reales seguirán siendo `Path`/`OsStr`; las conversiones
lossy solo se admitirán para presentación.

## Contratos propuestos

- `platform`: primitivas exclusivas por `cfg(target_os)`; Linux
  `renameat2(RENAME_NOREPLACE)`, `openat`/`unlinkat` con directorios abiertos;
  macOS `renameatx_np(RENAME_EXCL)`; Windows handles, File ID y movimiento
  exclusivo con garantías verificadas. Un backend inexistente NO podrá afirmar
  compatibilidad.
- `identity`: identidad (dev/inode o volumen/File ID), tipo y metadatos;
  snapshots no son hashes ni prueban igualdad de contenido. Verificar antes de
  borrar, y conservar el objeto ante incertidumbre. Para rutas adversariales
  usar handles del padre y operaciones relativas a ellos; `symlink_metadata`
  por ruta no basta.
- `operations`: crear exclusivamente, copiar a staging exclusivo en el
  filesystem destino, verificar escritura y fuente, publicar atómicamente sin
  reemplazar, y retirar fuente solamente tras validación completa. Separar
  atomicidad de publicación, integridad y durabilidad (`sync_all` y sincronía
  de directorios cuando se solicite durabilidad). Ante errores preservar
  fuentes y no borrar artefactos de identidad desconocida.
- `batch`: resultados individuales completados/fallidos/cancelados, incluso
  si falla el elemento 50 de 100. La UI mostrará el error y retendrá Undo para
  cada éxito. Nunca declarar transacciones globales para lotes.
- `history`: snapshots recientes por ejecución, límite explícito de memoria,
  actualización por identificador de entrada, bloqueo de operaciones
  destructivas mientras Undo/Redo está pendiente; no borrar copias alteradas
  ni carpetas con hijos inesperados. Compresión requiere identidad del
  archivo generado y confirmación explícita antes de eliminarlo.
- `executor`: cola acotada y un worker destructivo bajo demanda, sin hilo
  residente; cancelación cooperativa entre elementos. Serialización interna
  no sustituye las garantías frente a otros procesos.
- `trash`: Linux FreeDesktop con validación de propietario, sticky bit,
  permisos 0700 y directorios abiertos sin seguir symlinks; nombres no UTF-8
  codificados reversiblemente. Windows `IFileOperation`, macOS APIs nativas;
  ningún fallo podrá convertirse en eliminación permanente.

## Etapas de migración y criterios de aceptación

1. Extraer las primitivas de renombrado y la identidad de Linux. Fallar
   explícitamente cuando el filesystem no soporte exclusividad; probar
   colisiones y carreras. **Iniciado**.
2. Copias por staging, revalidación y publicación exclusiva; implementar
   movimientos entre dispositivos con preservación conservadora del origen.
3. Resultados parciales y worker serializado; adaptar UI de paste, drag,
   trash, Undo y Redo sin perder entradas por concurrencia.
4. Papelera Linux reforzada y eliminación recuperable; reescritura del
   historial con límites y snapshots actualizados.
5. Backends macOS y Windows, pruebas nativas y CI por arquitectura;
   separar build del motor del frontend Wayland.

Cada etapa exige pruebas sobre directorios temporales aislados, incluyendo
reemplazo del padre, modificaciones durante copia, disco lleno/inyección de
errores, 100 archivos con fallo intermedio, 100 ciclos Undo/Redo, Unicode,
bytes Unix no UTF-8, enlaces y sistemas de archivos de distintas semánticas.
Los tests de permisos y desconexión de volumen requieren entornos dedicados
y no deberán tocar datos del usuario.

## Garantías y limitaciones actuales (Linux)

`renameat2(RENAME_NOREPLACE)` evita reemplazar el destino si el filesystem lo
implementa. `ENOSYS`, `EINVAL` y `EOPNOTSUPP` ahora devuelven `Unsupported`;
`EXDEV` conserva el origen y devuelve error. Esto sacrifica funcionalidad de
movimientos entre volúmenes hasta disponer de staging verificado.
Las demás rutas del módulo `fs` todavía usan comprobaciones por ruta;
NO son seguras frente a cambios adversariales de padres/symlinks. Las
transferencias registran éxitos parciales y las copias publican tras staging,
pero Undo/Redo *parciales*, la papelera y los lotes distintos de transferencia
requieren la migración integral descrita arriba. El staging fallido se
conserva para no borrar objetos que pudieran haberse sustituido.

## Matriz verificada

| Motor | Compilación | Pruebas nativas | Papelera | GUI |
|---|---|---|---|---|
| Linux x86_64 | Ver resultado de CI/local | Ver resultado de CI/local | Parcial, requiere endurecimiento | Wayland |
| Linux ARM64 | No comprobado | No comprobado | No comprobado | No comprobado |
| Windows x86_64/ARM64 | No implementado | No comprobado | No implementado | No implementado |
| macOS x86_64/ARM64 | No implementado | No comprobado | No implementado | No implementado |

No extrapolar la compatibilidad del motor a la GUI. Baselines de reposo
proporcionadas: RSS ~1,8 MiB; PSS ~1,14 MiB; PSS_Anon ~224 KiB;
PSS_Shmem 0 tras idle release; un hilo en reposo. No se ha establecido una
medición equivalente antes/después de esta etapa. Medir copia grande, muchos
ficheros pequeños, memoria en transferencia, tamaño del historial, FDs/handles
y latencia de UI con el mismo entorno y carga de trabajo.

## Inventario de unsafe introducido en rfs

`src/rfs/platform/linux.rs`: llamada FFI a `libc::renameat2`; ambos
argumentos son `CString` propios vivos durante la llamada, sin punteros a
memoria no inicializada. Este bloque no garantiza ausencia de carreras en
padres reemplazables: la futura etapa con descriptores de directorio debe
abordar esa limitación. Otros bloques `unsafe` preexistentes fuera de rfs
requieren auditoría independiente.
`src/rfs/history.rs`: `openat` devuelve FDs propietarios mediante
`File::from_raw_fd` (RAII). `mkdirat`, `renameat2` y `unlinkat` usan
descriptores vivos y `CString` terminadas en NUL; la cuarentena nace 0700.
No supone protección contra otro proceso del mismo UID que pueda manipularla.
