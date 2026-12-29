# rfiles

- App Rust; rGUI está copiado en `vendor/rgui-*` para compilar sin el otro repositorio.
- El código compartido es `vendor/rgui-*/src` (incluido `rgui-iconc`); conserva los `Cargo.toml` y rutas de pruebas propios de este repo.
- Prueba en Linux: `cargo test --features wayland` y `cargo test --features x11`. No uses `--all-features` en Linux (activa Win32).
- Con `rGUI` como repositorio hermano, `./scripts/sync-rgui.sh "mensaje"` sincroniza `src`, hace commits y **pushea ambos repositorios**. No lo ejecutes sin autorización para publicar; ante conflictos, detente y resuélvelos manualmente.
