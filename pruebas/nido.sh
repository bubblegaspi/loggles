#!/bin/bash
# Un Hyprland aparte y sin ventana, para probar sin tocar la sesión abierta. Cerrar: kill $(cat <carpeta>/pid)
#   pruebas/nido.sh <carpeta> [monitor=modo,posición,escala[,giro]]...     y después: . <carpeta>/env
# Sin decir monitores: DP-3=1920x1080@60,0x0,1 DP-1=1920x1080@60,1920x0,1
set -e
d=$1; shift; [ $# -gt 0 ] || set -- DP-3=1920x1080@60,0x0,1 DP-1=1920x1080@60,1920x0,1; mkdir -p "$d/run"; chmod 700 "$d/run"; rm -rf "$d"/run/hypr "$d"/run/wayland-*
for m in "$@"; do IFS=, read -r modo sitio escala giro <<< "${m#*=}"
    echo "hl.monitor({ output = \"${m%%=*}\", mode = \"$modo\", position = \"$sitio\", scale = \"$escala\", transform = ${giro:-0} })"; done > "$d/hypr.lua"
cat >> "$d/hypr.lua" <<E
hl.config({ animations = { enabled = false }, input = { kb_layout = "es" }, ecosystem = { no_update_news = true, no_donation_nag = true },
    misc = { disable_hyprland_logo = true, disable_watchdog_warning = true, allow_session_lock_restore = true } })
E
env -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY="$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" \
    XDG_RUNTIME_DIR="$d/run" HYPRLAND_NO_SD_VARS=1 setsid Hyprland -c "$d/hypr.lua" > "$d/log" 2>&1 & echo $! > "$d/pid"
for i in $(seq 60); do sleep .1; ls "$d"/run/hypr/*/.socket.sock "$d"/run/wayland-? > /dev/null 2>&1 && break; done; sleep .5
cat > "$d/env" <<E
export XDG_RUNTIME_DIR=$d/run HYPRLAND_INSTANCE_SIGNATURE=$(ls "$d/run/hypr" | head -1) WAYLAND_DISPLAY=$(ls "$d/run" | grep -E '^wayland-[0-9]+$' | head -1)
unset DBUS_SESSION_BUS_ADDRESS DISPLAY
E
. "$d/env"; for m in "$@"; do hyprctl output create headless "${m%%=*}"; done; sleep .4; hyprctl output remove WAYLAND-1
