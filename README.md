# loggles

Pantalla de inicio de sesión para `greetd` con el aspecto de [lockles](https://github.com/bubblegaspi/lockles): el mismo
fondo, colores y elementos que tu pantalla de bloqueo, más el selector de sesión y los botones de energía.

*A greetd login screen for Hyprland that looks like your lock screen, written in Rust.*

![La pantalla de inicio](docs/inicio.jpg)

- **Sigue tu tema sola:** cuando cambias el fondo, los colores o las opciones de lockles, se copian al inicio de sesión.
- **Entrada rápida:** mientras escribes la contraseña trae a la memoria lo que tu escritorio usó la última vez.
- **Con salida de emergencia:** si la pantalla falla tres veces queda un inicio de sesión de texto, y si no arranca ni
  greetd, se abre GDM.
- **Para varias personas:** al elegir otra se ven su tema y su fondo, y se pone su teclado. Si solo hay una cuenta, el
  selector no sale.
- **El fondo sigue al ratón**, si quieres: en `lockles settings`, «Fondo», «También al iniciar sesión». Empieza apagado.
- Recuerda el último usuario y la sesión de cada uno, y abre el llavero de GNOME.
- En español o en inglés, según el idioma del sistema, y con cualquier combinación de monitores.

## Antes de instalar

El instalador está hecho para **Arch Linux** (usa `pacman`) y da por hecho que tienes **Hyprland**, y **GDM** instalado como
respaldo. En otro sistema hay que adaptar `instalar.sh` y `sistema/`. Es una pantalla de inicio de sesión: ten a mano otra
forma de entrar, como una consola (Ctrl+Alt+F3), hasta comprobar que te funciona.

## Instalar

lockles se usa como biblioteca y tiene que estar en la carpeta de al lado:

```sh
git clone https://github.com/bubblegaspi/lockles
git clone https://github.com/bubblegaspi/loggles
cd loggles
cargo build --release
target/release/loggles test      # la muestra sobre tu sesión 10 segundos; vale cualquier contraseña

sudo ./instalar.sh               # instala o actualiza, sin cambiar la pantalla de inicio que usas
sudo ./instalar.sh enable        # loggles en vez de GDM, desde el próximo arranque
sudo ./instalar.sh disable       # vuelve a GDM
```

Si después agregas una cuenta, ejecuta otra vez `sudo ./instalar.sh` para que también se vea su tema.

lockles va dentro de loggles. Si actualizas lockles, una notificación te recuerda que aquí sigue el de antes: se pone al
día con `cargo build --release && sudo ./instalar.sh`.

Para los fondos animados, instala antes [papples](https://github.com/bubblegaspi/papples) en `~/.local/bin`.

## Usar

Escribe la contraseña y Entrar. Las flechas arriba y abajo cambian de sesión, y el tabulador, de usuario si hay varios.

```
loggles test [segundos]         la muestra sobre la sesión abierta
loggles sync                    copia ahora el tema; normalmente lo hace solo loggles-sincronizar.path
loggles preload                 lo usa loggles-precarga.service
```

La carga por adelantado necesita `loginctl enable-linger` para empezar antes de entrar. Se quita con
`systemctl --user disable loggles-precarga`.

## Si algo va mal

Ctrl+Alt+F3, entra en la consola y ejecuta `sudo ./instalar.sh disable`. El registro está en:

```sh
journalctl -b -t loggles + _SYSTEMD_UNIT=loggles.service
```

### NVIDIA: varios segundos en negro al entrar

Con monitores a más Hz que su frecuencia preferida, cada cambio de modo puede congelar la imagen unos 3 segundos
([aquamarine#515](https://github.com/hyprwm/aquamarine/issues/515)); en el registro del kernel sale `Flip event timeout`.
Se evita si la consola ya arranca a la frecuencia del escritorio, con `video=DP-3:1920x1080@240` en las opciones del kernel.
Con systemd-boot:

```sh
sudo pruebas/arranque_hz.sh          # lo prueba en un solo arranque
sudo pruebas/arranque_hz.sh fijar    # lo deja para siempre
sudo pruebas/arranque_hz.sh quitar   # lo deshace: hazlo antes de cambiar de monitor, de puerto o de Hz
```

`pruebas/medir_consola.py` mide esos parones desde una consola de texto.

## Cómo funciona

greetd comprueba la contraseña, Hyprland pone los monitores y nace ya bloqueado con la pantalla de lockles dentro. Al
entrar, ese Hyprland se cierra y greetd abre tu sesión, que recibe el entorno de `systemd --user`; `~/.profile` no se lee.

| Archivo | Qué hace |
|---|---|
| `src/anfitrion.rs` | lo que lanza greetd: levanta y cierra Hyprland, y decide qué hacer si falla |
| `src/greetd.rs` | el protocolo de greetd |
| `src/sesiones.rs` | usuarios, sesiones instaladas y memoria |
| `src/sincronizar.rs` | copia el tema de cada uno a `/var/lib/loggles/casas`, porque la cuenta `greeter` no puede leer sus carpetas |
| `src/precarga.rs` | lee por adelantado lo que apuntó en `~/.cache/loggles/precarga` |
| `sistema/` | PAM, greetd y systemd. No se modifica ningún archivo de otros paquetes |

Pruebas: `cargo test`, y `pruebas/greetd.sh`, que usa el greetd de verdad en un espacio de usuarios aparte.
`LOGGLES_CARPETA` cambia de sitio `/var/lib/loggles`.

## Relacionados

- [lockles](https://github.com/bubblegaspi/lockles): la pantalla de bloqueo.
- [papples](https://github.com/bubblegaspi/papples): fondos de pantalla con imágenes y vídeos.

## Licencia

[MIT](LICENSE)
