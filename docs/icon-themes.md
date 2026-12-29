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
lo omite. Luego se puede elegir en Settings → Appearance → Icon pack o con
`:icons use RFiles` o `:icons use Bootstrap`.

Para probar un paquete RPACK v2 directamente sin instalarlo:

```sh
RFILES_ICON_PACK=/ruta/al/archivo/icons.rpack rfiles
```

Sólo se abre ese paquete. Al primer uso se preparan como máximo 13 iconos
de archivo y uno de carpeta; los iconos ausentes conservan el dibujo nativo.
Los badges de enlaces simbólicos también se conservan. No hay SVG durante
el render ni se lanzan procesos o hilos adicionales.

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
