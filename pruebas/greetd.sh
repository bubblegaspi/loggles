#!/bin/bash
# Prueba el protocolo con el greetd de verdad, en un espacio de usuarios aparte: no toca el sistema.
#   pruebas/greetd.sh [ruta de greetd]
# Con la contraseña mal dos veces y bien la tercera tiene que empezar la sesión de «persona».
set -e
cd "$(dirname "$0")/.."
greetd=$(realpath "${1:-/usr/bin/greetd}")
d=$(mktemp -d /tmp/loggles-greetd.XXXX); trap 'rm -rf "$d"' EXIT
prueba=$(cargo test --release --no-run --message-format=json 2>/dev/null | grep -o '"executable":"[^"]*"' | tail -1 | cut -d'"' -f4)
cargo build --release 2>/dev/null
cp "$greetd" "$d/greetd"; cp "$prueba" "$d/prueba"; cp target/release/loggles "$d/loggles"; cp sistema/{pam-loggles,pam-loggles-greeter,greetd.toml} "$d/"
# greetd bloquea su memoria; aquí no es root de verdad y el límite (8 MB) no deja cargar los módulos de PAM.
echo 'int mlockall(int f) { return 0; }' | cc -shared -fPIC -x c -o "$d/sin_bloqueo.so" -
clave=$(openssl passwd -6 'la "buena" ñ\')
cat > "$d/dentro.sh" <<E
set -e
# Una copia de lo poco que hace falta de /etc; el de verdad queda tapado.
mount -t tmpfs tmpfs /mnt; cp -r /etc/pam.d /etc/security /etc/ld.so.cache /etc/nsswitch.conf /etc/login.defs /etc/shells /mnt/ 2>/dev/null || true; touch /mnt/environment; mount --bind /mnt /etc
mount -t tmpfs tmpfs /run; mount -t tmpfs -o mode=1777 tmpfs /tmp; mount -t proc proc /proc
printf 'root:x:0:0::/:/bin/sh\ngreeter:x:900:900::/:/bin/sh\npersona:x:1000:1000::/tmp:/bin/sh\n' > /etc/passwd
printf 'root:x:0:\ngreeter:x:900:\npersona:x:1000:\n' > /etc/group
printf 'root:!:1::::::\ngreeter:!:1::::::\npersona:%s:19000::::::\n' '$clave' > /etc/shadow; chmod 600 /etc/shadow
cp /opt/pam-loggles /etc/pam.d/loggles; cp /opt/pam-loggles-greeter /etc/pam.d/loggles-greeter
printf '#!/bin/sh\n{ id -un; env | sort; } > /tmp/entro\n' > /tmp/sesion; chmod 755 /tmp/sesion
sed -e 's/^vt = 1/vt = "none"/' -e 's#^command = .*#command = "env LOGGLES_PROGRAMA=/opt/loggles /opt/prueba --ignored --nocapture con_greetd_de_verdad"#' /opt/greetd.toml > /etc/greetd.toml
# Lo que PAM manda al registro del sistema.
mkdir -p /run/systemd/journal; python3 -I -c "
import socket; s = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM); s.bind('/run/systemd/journal/dev-log')
while True: print('pam:', s.recv(4096).decode(errors='replace'), flush=True)" > /tmp/pam 2>&1 & sleep .3; chmod 666 /run/systemd/journal/dev-log
LD_PRELOAD=/opt/sin_bloqueo.so /opt/greetd --config /etc/greetd.toml > /tmp/registro 2>&1 &
for i in \$(seq 150); do [ -s /tmp/entro ] && break; sleep .1; done; sleep .2
[ -s /tmp/entro ] || grep -hE "error|^pam" /tmp/registro /tmp/pam; grep -E '^test ' /tmp/registro; grep -ohE 'unlocked keyring|session opened for user persona' /tmp/pam; echo '-- la sesión:'; cat /tmp/entro
E
chmod -R go+rX "$d"
unshare --user --map-auto --map-root-user --mount --pid --fork --kill-child bash -c "mount --bind $d /opt; bash /opt/dentro.sh"
