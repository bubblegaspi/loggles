#!/bin/bash
# sudo ./instalar.sh             instala o actualiza; no cambia qué pantalla de inicio se usa
# sudo ./instalar.sh activar     desde el próximo arranque, loggles en vez de GDM
# sudo ./instalar.sh desactivar  vuelve a GDM desde el próximo arranque
set -euo pipefail
cd "$(dirname "$0")"
[ "$(id -u)" = 0 ] || { echo "Hace falta sudo: sudo ./instalar.sh $*"; exit 1; }

case "${1:-}" in
activar)
    [ -x /usr/local/lib/loggles/loggles ] && [ -f /var/lib/loggles/casa/pantallas ] || { echo "Primero: sudo ./instalar.sh"; exit 1; }
    systemctl disable gdm.service
    systemctl enable loggles.service || { systemctl enable gdm.service; exit 1; }
    echo "Listo: loggles sale en el próximo arranque. Para volver: sudo ./instalar.sh desactivar"
    ;;
desactivar)
    systemctl disable loggles.service
    systemctl enable gdm.service
    echo "Listo: vuelve GDM en el próximo arranque."
    ;;
"")
    persona=${SUDO_USER:-}
    [ -n "$persona" ] && [ "$persona" != root ] || { echo "Ejecútalo con sudo desde tu cuenta."; exit 1; }
    casa=$(getent passwd "$persona" | cut -d: -f6)
    [ -x target/release/loggles ] || { echo "Primero: cargo build --release"; exit 1; }

    pacman -S --needed --noconfirm greetd
    install -Dm755 target/release/loggles /usr/local/lib/loggles/loggles
    install -d /usr/local/bin
    ln -sfn ../lib/loggles/loggles /usr/local/bin/loggles
    # Para los fondos animados. Una copia de root: esta pantalla recibe contraseñas.
    if [ -x "$casa/.local/bin/papples" ]; then install -m755 "$casa/.local/bin/papples" /usr/local/lib/loggles/papples; fi
    install -Dm644 sistema/pam-loggles /etc/pam.d/loggles
    install -Dm644 sistema/pam-loggles-greeter /etc/pam.d/loggles-greeter
    install -Dm644 sistema/greetd.toml /etc/loggles/greetd.toml
    install -Dm644 sistema/loggles.service /etc/systemd/system/loggles.service
    for u in path service; do install -Dm644 sistema/loggles-sincronizar.$u /etc/systemd/user/loggles-sincronizar.$u; done

    install -Dm644 sistema/loggles-precarga.service /etc/systemd/user/loggles-precarga.service

    # `casa` la escribe la persona y la lee la pantalla, y nadie más: ahí van sus fondos.
    install -d -m755 /var/lib/loggles
    install -d -o "$persona" -g greeter -m2750 /var/lib/loggles/casa
    install -d -o greeter -g greeter -m700 /var/lib/loggles/memoria
    if [ ! -f /var/lib/loggles/memoria/ultima ]; then
        sesion=$(sed -n 's/^Session=//p' "/var/lib/AccountsService/users/$persona" 2>/dev/null | head -1 || true)
        printf 'ultimo = %s\nsesion.%s = %s\n' "$persona" "$persona" "${sesion:-hyprland}" > /var/lib/loggles/memoria/ultima
        chown greeter:greeter /var/lib/loggles/memoria/ultima
    fi

    systemctl daemon-reload
    suyo() { systemctl --user --machine="$persona@.host" "$@"; }
    suyo daemon-reload
    suyo enable --now loggles-sincronizar.path
    suyo start loggles-sincronizar.service
    # Sin empezarlo ahora: apuntaría a mitad de la sesión y perdería lo que ya se cerró.
    suyo enable loggles-precarga.service
    if systemctl is-enabled --quiet loggles.service; then
        echo "Actualizada. Se verá la próxima vez que salga la pantalla de inicio."
    else
        echo "Instalada, pero todavía sin usar; para cambiar: sudo ./instalar.sh activar"
    fi
    ;;
*) sed -n '2,4p' "$0"; exit 1 ;;
esac
