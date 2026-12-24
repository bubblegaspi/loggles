# umbral

Pantalla de inicio de sesión en Rust. `greetd` comprueba la contraseña, Hyprland pone los monitores y lo que se ve es la pantalla de `candado` (`~/Proyectos/candado`, que aquí se usa como biblioteca): mismo fondo, colores y elementos, más el selector de sesión y los botones de suspender, reiniciar y apagar.

```
cargo build --release
sudo ./instalar.sh             instala o actualiza; no cambia qué pantalla de inicio se usa
sudo ./instalar.sh activar     desde el próximo arranque, umbral en vez de GDM
sudo ./instalar.sh desactivar  vuelve a GDM desde el próximo arranque

umbral probar [segundos]       la muestra sobre la sesión abierta (cualquier contraseña vale)
umbral sincronizar             copia ahora el tema; normalmente lo hace solo umbral-sincronizar.path
umbral precargar               lo usa umbral-precarga.service: trae a la memoria lo que abre el escritorio
```

Con las flechas arriba y abajo se cambia de sesión, y con el tabulador, de usuario si hay varios. Recuerda lo último que eligió cada uno.

- `src/anfitrion.rs`: lo que lanza greetd. Levanta Hyprland ya bloqueado con la pantalla dentro y lo cierra al entrar. Si falla tres veces seguidas queda el inicio de sesión de texto (`agreety`); si no arranca ni greetd, `umbral.service` levanta GDM.
- `src/greetd.rs`: el protocolo de greetd. `src/sesiones.rs`: usuarios, sesiones instaladas y memoria.
- `src/sincronizar.rs`: la cuenta `greeter` no puede leer la casa del usuario, así que lo necesario se copia a `/var/lib/umbral/casa`.
- `src/precarga.rs`: al encender lee del disco lo que el escritorio usó la última vez (`~/.cache/umbral/precarga`) mientras se escribe la contraseña; 25 segundos después de entrar vuelve a apuntarlo. Necesita `loginctl enable-linger` para empezar antes de entrar. Se quita con `systemctl --user disable umbral-precarga`.
- `sistema/`: PAM (como el de GDM, para que se abra el llavero), greetd y systemd. No se modifica ningún archivo de otros paquetes.
- La sesión recibe el entorno de `systemd --user`, como con GDM; `~/.profile` no se lee.

Si algo va mal: Ctrl+Alt+F3, entrar en la consola y `sudo ./instalar.sh desactivar`. El registro está en `journalctl -b -t umbral + _SYSTEMD_UNIT=umbral.service`.

Pruebas: `cargo test` y `pruebas/greetd.sh`, que usa el greetd de verdad y los archivos de `sistema/` en un espacio de usuarios aparte. `UMBRAL_CARPETA` cambia de sitio `/var/lib/umbral`.
