#!/bin/bash
# Prepara UN arranque con la consola a la misma frecuencia que el escritorio, para ver si NVIDIA deja de
# pararse al cambiar de modo. No cambia la entrada normal: el arranque siguiente vuelve a ser el de siempre.
#   sudo pruebas/arranque_hz.sh           preparar y después reiniciar
#   sudo pruebas/arranque_hz.sh fijar     dejarlo para siempre en la entrada normal (guarda una copia)
#   sudo pruebas/arranque_hz.sh quitar    borrar la entrada de prueba y deshacer «fijar»
set -euo pipefail
export LC_ALL=C
[ "$(id -u)" = 0 ] || { echo "Hace falta sudo."; exit 1; }
raiz=${RAIZ_BOOT:-$(bootctl --print-boot-path)}/loader/entries
prueba=$raiz/loggles-prueba-hz.conf
if [ "${1:-}" = quitar ]; then
    rm -fv "$prueba"
    for copia in "$raiz"/*.conf.antes-de-loggles; do
        [ -f "$copia" ] && mv -v "$copia" "${copia%.antes-de-loggles}"
    done
    exit 0
fi
actual=${ENTRADA:-$(bootctl status --no-pager 2>/dev/null | sed -n 's/^ *Current Entry: *//p')}
if [ "${1:-}" = fijar ] && [ "$actual" = loggles-prueba-hz.conf ]; then
    # La prueba se copió de la entrada normal: es la que arranca el mismo kernel con las mismas opciones.
    actual=
    sin_video() { sed -E '/^title/d; s/ video=[^ ]*//g; s/ +$//' "$1"; }
    for e in "$raiz"/*.conf; do
        [ "$e" != "$prueba" ] && [ "$(sin_video "$e")" = "$(sin_video "$prueba")" ] && actual=${e##*/}
    done
    [ -n "$actual" ] || { echo "No encuentro la entrada de la que salió la prueba. No se cambió nada."; exit 1; }
fi
[ -f "$raiz/$actual" ] || { echo "No encuentro la entrada actual ($raiz/$actual). No se cambió nada."; exit 1; }
[ "$actual" != loggles-prueba-hz.conf ] || { echo "Ya estás en el arranque de prueba; reinicia primero."; exit 1; }
[ "$(grep -c '^options' "$raiz/$actual")" = 1 ] || { echo "La entrada $actual no tiene una sola línea de opciones. No se cambió nada."; exit 1; }
video=$(awk '$1 == "monitor" { printf " video=%s:%dx%d@%d", $2, $3, $4, $5 + 0.5 }' "${PANTALLAS:-/var/lib/loggles/casas/${SUDO_USER:-$USER}/pantallas}")
[ -n "$video" ] || { echo "No sé qué monitores hay. No se cambió nada."; exit 1; }
if [ "${1:-}" = fijar ]; then
    grep -q '^options.* video=' "$raiz/$actual" && { echo "La entrada $actual ya lleva video=. No se cambió nada."; exit 1; }
    nueva=$(sed -E "s/^(options.*[^ ]) *$/\1$video/" "$raiz/$actual")
    grep -qF "$video" <<< "$nueva" || { echo "No se pudo preparar. No se cambió nada."; exit 1; }
    cp "$raiz/$actual" "$raiz/$actual.antes-de-loggles"
    printf '%s\n' "$nueva" > "$raiz/$actual.nueva"
    sync
    mv "$raiz/$actual.nueva" "$raiz/$actual"
    rm -f "$prueba"
    sync
    echo "Listo: $actual arrancará siempre con$video"
    exit
fi
sed -E "s/^(options.*[^ ]) *$/\1$video/; s/^title.*/title Prueba de loggles (consola a la frecuencia del escritorio)/" "$raiz/$actual" > "$prueba"
grep -qF "$video" "$prueba" || { rm -f "$prueba"; echo "No se pudo preparar. No se cambió nada."; exit 1; }
${BOOTCTL:-bootctl} set-oneshot loggles-prueba-hz.conf
echo "Listo: solo el próximo arranque usará$video"
