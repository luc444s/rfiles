# Iconos externos en rfiles — beta opt-in

**Estado: beta opt-in.** El comportamiento predeterminado **no cambia**: rfiles usa los iconos nativos.
Los paquetes incluidos son **RFiles** (`themes/rfiles.rpack`, 24 iconos,
fuente en `themes/rfiles-icons/`) y **Bootstrap** (`themes/bootstrap.rpack`,
2051 iconos tintables; licencia en `themes/bootstrap/LICENSE`). Ambos vienen
incrustados en el binario y se instalan o refrescan automáticamente en el
directorio de paquetes del usuario al arrancar rfiles. También se pueden
preinstalar desde Cargo:

```sh
cargo install-rfiles-pack
```

`cargo install-rfiles` también lo instala junto con el binario; `--no-pack`
lo omite. Luego se puede elegir en Settings → Themes → Icon pack o con
`:icons use RFiles` o `:icons use Bootstrap`.

Para probar un paquete RPACK v2 directamente sin instalarlo:

```sh
RFILES_ICON_PACK=/ruta/al/archivo/icons.rpack rfiles
```

Sólo se abre ese paquete. Al primer uso se preparan como máximo 13 iconos
de archivo y uno de carpeta; los iconos ausentes conservan el dibujo nativo.
Los badges de enlaces simbólicos también se conservan. No hay SVG durante
el render ni se lanzan procesos o hilos adicionales.

También se incluye el pack **Geometrized** (24 SVG simplificados a partir de
`themes/rfiles-icons/`, licencia MIT). Para regenerarlo:

```sh
cargo run --manifest-path vendor/rgui-iconc/Cargo.toml --bin rgui-iconc -- geometrize themes/rfiles-icons -o themes/geometrized-icons
cargo run --manifest-path vendor/rgui-iconc/Cargo.toml --bin rgui-iconc -- compile themes/geometrized-icons --license LICENSE --license-id MIT --title "Geometrized Icons" --size 48 --scale 1 --current-color '#58a6e0' -o themes/geometrized.rpack
```

El subcomando `geometrize` acepta `--threshold`, `--quantize`, `--max-nodes`,
`--flat-colors` y `--tint`. Settings → Themes → Icons muestra 24 iconos y un
tile `+`: desde ahí se puede introducir o pegar una ruta SVG y editar el pack
Custom. El botón Import pack acepta una ruta de directorio/archivo de tema y
una ruta explícita al archivo de licencia. También se admiten SVG soltados sobre
la galería mediante `text/uri-list`. Al editar un pack incluido, RFiles y
Geometrized se duplican a Custom a partir de sus SVG si el checkout fuente
está disponible; de lo contrario hay que aportar un SVG con Replace SVG.
Bootstrap requiere aportar
un SVG mediante Replace SVG para reemplazar la forma o geometrizar; los cambios
de color (tinta, color único o mapeo) se aplican en el propio pack sin cambiar
a Custom. Los cambios de tinta y mapeo de colores se guardan
en `icon-sources/<pack>/overrides` y se aplican a la geometría RPACK en memoria,
sin analizar SVG al dibujar.
Los packs importados FreeDesktop quedan instalados sin fuentes editables; sus
roles se pueden reemplazar en Custom con SVG del usuario y el pack se puede
eliminar desde Settings.

Limitaciones respecto a [la especificación](customization-spec.md): no hay
selector de archivos nativo; la ruta se escribe o pega. El mapeo de colores
selecciona uno de los colores únicos del SVG cada vez y admite destino hex o
nombre de rol de tema, sin desplegable. Geometrize aplica el cambio
inmediatamente sin vista previa antes/después. New pack solicita un primer SVG
antes de instalar el pack vacío; restaurar su último icono devuelve a Native.

Los nombres reconocidos actualmente son `file-archive`, `file-code`,
`file-config`, `file-doc`, `file-docx`, `file-generic`, `file-pdf`, `file-ppt`,
`file-pptx`, `file-txt`, `file-xls`, `file-xlsx`, `image-x-generic` y `folder`.
La vista previa usa el viewBox, tamaño y escala incrustados en RPACK v2. Si el
paquete está marcado `tint=foreground` (por ejemplo Bootstrap), los iconos
monocromos adoptan el color de texto del tema activo para funcionar en modo
claro y oscuro.
Desde el intérprete Vim existente se admiten
`:icons`, `:icons list`, `:icons use NOMBRE`, `:icons info NOMBRE`,
`:icons reload`, `:icons remove NOMBRE` y `:icons reset`; el cambio se
aplica inmediatamente. La eliminación se niega si el directorio contiene
archivos inesperados.
La importación con `rgui-iconc import` admite directorios y archivos ZIP,
tar, tar.gz y tar.xz; sigue `Inherits` entre temas hermanos del bundle y
respeta aliases simbólicos contenidos en el tema. El paquete RFiles incluido
se regenera con el compilador nativo:

```sh
cargo run --release --manifest-path vendor/rgui-iconc/Cargo.toml --bin rgui-iconc -- \
  compile themes/rfiles-icons --license LICENSE --license-id MIT \
  --title "RFiles Icons" --size 48 --scale 1 --current-color '#58a6e0' \
  -o themes/rfiles.rpack
```

Settings muestra los paquetes instalados al abrirse en un desplegable y permite
elegir **Native** o uno de ellos. La elección
se guarda en `$XDG_CONFIG_HOME/rfiles/icon_pack` (o `~/.config/rfiles/icon_pack`)
y se restaura al arrancar; `RFILES_ICON_PACK` tiene prioridad para pruebas sin
guardar el cambio. `:icons use` y `:icons reset` también actualizan esa
preferencia. La instalación
exige el CLI `rgui-iconc install/import` y una licencia explícita;
no hay `:icons install` todavía. No presentar
esta beta como compatibilidad completa con temas FreeDesktop.
