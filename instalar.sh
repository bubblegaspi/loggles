#!/bin/bash
# sudo ./instalar.sh           instala o actualiza; no cambia qué pantalla de inicio se usa
# sudo ./instalar.sh enable    desde el próximo arranque, loggles en vez de GDM
# sudo ./instalar.sh disable   vuelve a GDM desde el próximo arranque
set -euo pipefail
cd "$(dirname "$0")"

idioma=${LC_ALL:-${LC_MESSAGES:-${LANG:-$(sed -n 's/^LANG=//p' /etc/locale.conf 2>/dev/null | tr -d '"')}}}
di() { case "$idioma" in es*) echo "$1" ;; *) echo "$2" ;; esac; }
ayuda() {
    di "sudo ./instalar.sh           instala o actualiza; no cambia qué pantalla de inicio se usa
sudo ./instalar.sh enable    desde el próximo arranque, loggles en vez de GDM
sudo ./instalar.sh disable   vuelve a GDM desde el próximo arranque" \
       "sudo ./instalar.sh           installs or updates; does not change which login screen is used
sudo ./instalar.sh enable    from the next boot, loggles instead of GDM
sudo ./instalar.sh disable   goes back to GDM from the next boot"
}

case "${1:-}" in "" | enable | disable) ;; *) ayuda; exit 1 ;; esac
[ "$(id -u)" = 0 ] || { di "Hace falta sudo: sudo ./instalar.sh $*" "It needs sudo: sudo ./instalar.sh $*"; exit 1; }

case "${1:-}" in
enable)
    [ -x /usr/local/lib/loggles/loggles ] && compgen -G '/var/lib/loggles/casas/*/pantallas' > /dev/null || { di "Primero: sudo ./instalar.sh" "First: sudo ./instalar.sh"; exit 1; }
    systemctl disable gdm.service
    systemctl enable loggles.service || { systemctl enable gdm.service; exit 1; }
    di "Listo: loggles sale en el próximo arranque. Para volver: sudo ./instalar.sh disable" \
       "Done: loggles will show at the next boot. To go back: sudo ./instalar.sh disable"
    ;;
disable)
    systemctl disable loggles.service
    systemctl enable gdm.service
    di "Listo: vuelve GDM en el próximo arranque." "Done: GDM is back at the next boot."
    ;;
"")
    persona=${SUDO_USER:-}
    [ -n "$persona" ] && [ "$persona" != root ] || { di "Ejecútalo con sudo desde tu cuenta." "Run it with sudo from your own account."; exit 1; }
    casa=$(getent passwd "$persona" | cut -d: -f6)
    [ -x target/release/loggles ] || { di "Primero: cargo build --release" "First: cargo build --release"; exit 1; }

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
    for u in sincronizar.path sincronizar.service precarga.service; do install -Dm644 sistema/loggles-$u /etc/systemd/user/loggles-$u; done

    install -d -m755 /var/lib/loggles /var/lib/loggles/casas
    install -d -o greeter -g greeter -m700 /var/lib/loggles/memoria
    # Antes había una sola casa.
    if [ -d /var/lib/loggles/casa ]; then
        dueno=$(stat -c %U /var/lib/loggles/casa)
        [ -e "/var/lib/loggles/casas/$dueno" ] || mv -T /var/lib/loggles/casa "/var/lib/loggles/casas/$dueno"
    fi
    # Una por persona: la escribe ella y la lee la pantalla, y nadie más. Ahí van sus fondos.
    while IFS=: read -r nombre _ id _ _ _ concha; do
        [ "$id" -ge 1000 ] && [ "$id" -lt 60000 ] || continue
        case "$concha" in */nologin | */false) continue ;; esac
        install -d -o "$nombre" -g greeter -m2750 "/var/lib/loggles/casas/$nombre"
    done < /etc/passwd
    if [ ! -f /var/lib/loggles/memoria/ultima ]; then
        sesion=$(sed -n 's/^Session=//p' "/var/lib/AccountsService/users/$persona" 2>/dev/null | head -1 || true)
        printf 'ultimo = %s\nsesion.%s = %s\n' "$persona" "$persona" "${sesion:-hyprland}" > /var/lib/loggles/memoria/ultima
        chown greeter:greeter /var/lib/loggles/memoria/ultima
    fi

    systemctl daemon-reload
    # Cada persona copia su tema al entrar y cuando lo cambia.
    systemctl --global enable loggles-sincronizar.path loggles-sincronizar.service
    suyo() { timeout 90 systemctl --user --machine="$persona@.host" "$@"; }
    suyo daemon-reload
    suyo restart loggles-sincronizar.path
    suyo start --wait loggles-sincronizar.service || di "Tu tema no se pudo copiar del todo: journalctl --user -u loggles-sincronizar" "Your theme could not be fully copied: journalctl --user -u loggles-sincronizar"
    # Sin empezarlo ahora: apuntaría a mitad de la sesión y perdería lo que ya se cerró.
    suyo enable loggles-precarga.service
    if systemctl is-enabled --quiet loggles.service; then
        di "Actualizada. Se verá la próxima vez que salga la pantalla de inicio." "Updated. You will see it the next time the login screen shows."
    else
        di "Instalada, pero todavía sin usar; para cambiar: sudo ./instalar.sh enable" "Installed, but not in use yet; to switch: sudo ./instalar.sh enable"
    fi
    ;;
esac
