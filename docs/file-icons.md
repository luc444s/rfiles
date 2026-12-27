# Iconos de tipos de archivo

Los 12 SVG de `assets/icons/files/` proceden de `rfiles-icons-v2.zip`.
Los iconos de carpeta y navegación son independientes de esta colección.
Los archivos genéricos usan `file-generic` y los de texto `file-txt`;
las imágenes conservan su icono anterior porque esta colección no incluye uno.

`tools/compile_svg.rs` transforma rutas (incluidas curvas), rectángulos,
círculos, colores y transparencias en comandos geométricos Rust de
`src/file_icon_data.rs`. El renderer rellena polígonos por filas y dibuja
trazos y primitivas al tamaño y escala físicos solicitados: **no se incluyen
bitmaps RGBA ni se parsean SVG durante el render**. No hay dependencias de
SVG en tiempo de ejecución ni para regenerar el archivo.

Regeneración:

```sh
rustc --edition 2021 -O tools/compile_svg.rs -o /tmp/opencode/compile_svg
/tmp/opencode/compile_svg assets/icons/files src/file_icon_data.rs
rustc --edition 2021 --test tools/compile_svg.rs -o /tmp/opencode/compile_svg_tests
/tmp/opencode/compile_svg_tests
cargo test --locked
cargo build --release --locked
```

El compilador está deliberadamente limitado a la sintaxis utilizada por
estos doce recursos (`#rrggbb`, grupos de color, rectángulos, círculos,
paths M/L/H/V/Q/C/S/Z, relativos y absolutos). Los trazos circulares
discontinuos se aproximan con pequeños arcos. No es un parser SVG universal.
Las fuentes SVG y el código generado se versionan juntos para poder compilar
Win32 sin ninguna herramienta adicional. El mismo compilador genera la
geometría de las carpetas estándar de This PC desde `assets/icons/folders/`
hacia `src/folder_icon_data.rs`.
