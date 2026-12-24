#!/bin/bash
# sudo ./instalar.sh             instala o actualiza; no cambia qué pantalla de inicio se usa
# sudo ./instalar.sh activar     desde el próximo arranque, umbral en vez de GDM
# sudo ./instalar.sh desactivar  vuelve a GDM desde el próximo arranque
set -euo pipefail
cd "$(dirname "$0")"
[ "$(id -u)" = 0 ] || { echo "Hace falta sudo: sudo ./instalar.sh $*"; exit 1; }

case "${1:-}" in
activar)
    [ -x /usr/local/lib/umbral/umbral ] && [ -f /var/lib/umbral/casa/pantallas ] || { echo "Primero: sudo ./instalar.sh"; exit 1; }
    systemctl disable gdm.service
    systemctl enable umbral.service || { systemctl enable gdm.service; exit 1; }
    echo "Listo: umbral sale en el próximo arranque. Para volver: sudo ./instalar.sh desactivar"
    ;;
desactivar)
    systemctl disable umbral.service
    systemctl enable gdm.service
    echo "Listo: vuelve GDM en el próximo arranque."
    ;;
"")
    persona=${SUDO_USER:-}
    [ -n "$persona" ] && [ "$persona" != root ] || { echo "Ejecútalo con sudo desde tu cuenta."; exit 1; }
    casa=$(getent passwd "$persona" | cut -d: -f6)
    [ -x target/release/umbral ] || { echo "Primero: cargo build --release"; exit 1; }

    pacman -S --needed --noconfirm greetd
    install -Dm755 target/release/umbral /usr/local/lib/umbral/umbral
    install -d /usr/local/bin
    ln -sfn ../lib/umbral/umbral /usr/local/bin/umbral
    # Para los fondos animados. Una copia de root: esta pantalla recibe contraseñas.
    if [ -x "$casa/.local/bin/telon" ]; then install -m755 "$casa/.local/bin/telon" /usr/local/lib/umbral/telon; fi
    install -Dm644 sistema/pam-umbral /etc/pam.d/umbral
    install -Dm644 sistema/pam-umbral-greeter /etc/pam.d/umbral-greeter
    install -Dm644 sistema/greetd.toml /etc/umbral/greetd.toml
    install -Dm644 sistema/umbral.service /etc/systemd/system/umbral.service
    for u in path service; do install -Dm644 sistema/umbral-sincronizar.$u /etc/systemd/user/umbral-sincronizar.$u; done

    install -Dm644 sistema/umbral-precarga.service /etc/systemd/user/umbral-precarga.service

    # `casa` la escribe la persona y la lee la pantalla, y nadie más: ahí van sus fondos.
    install -d -m755 /var/lib/umbral
    install -d -o "$persona" -g greeter -m2750 /var/lib/umbral/casa
    install -d -o greeter -g greeter -m700 /var/lib/umbral/memoria
    if [ ! -f /var/lib/umbral/memoria/ultima ]; then
        sesion=$(sed -n 's/^Session=//p' "/var/lib/AccountsService/users/$persona" 2>/dev/null | head -1 || true)
        printf 'ultimo = %s\nsesion.%s = %s\n' "$persona" "$persona" "${sesion:-hyprland}" > /var/lib/umbral/memoria/ultima
        chown greeter:greeter /var/lib/umbral/memoria/ultima
    fi

    systemctl daemon-reload
    suyo() { systemctl --user --machine="$persona@.host" "$@"; }
    suyo daemon-reload
    suyo enable --now umbral-sincronizar.path
    suyo start umbral-sincronizar.service
    # Ahora solo apunta lo que está abierto; empieza a leerlo en el próximo arranque.
    suyo enable umbral-precarga.service
    suyo restart umbral-precarga.service
    if systemctl is-enabled --quiet umbral.service; then
        echo "Actualizada. Se verá la próxima vez que salga la pantalla de inicio."
    else
        echo "Instalada, pero todavía sin usar; para cambiar: sudo ./instalar.sh activar"
    fi
    ;;
*) sed -n '2,4p' "$0"; exit 1 ;;
esac
