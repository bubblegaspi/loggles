#!/bin/bash
# Prepara UN arranque con la consola a la misma frecuencia que el escritorio, para ver si NVIDIA deja de
# pararse al cambiar de modo. No cambia la entrada normal: el arranque siguiente vuelve a ser el de siempre.
#   sudo pruebas/arranque_hz.sh           preparar y después reiniciar
#   sudo pruebas/arranque_hz.sh quitar    borrar la entrada de prueba
set -euo pipefail
export LC_ALL=C
[ "$(id -u)" = 0 ] || { echo "Hace falta sudo."; exit 1; }
raiz=${RAIZ_BOOT:-$(bootctl --print-boot-path)}/loader/entries
prueba=$raiz/umbral-prueba-hz.conf
if [ "${1:-}" = quitar ]; then
    rm -fv "$prueba"
    exit
fi
actual=${ENTRADA:-$(bootctl status --no-pager 2>/dev/null | sed -n 's/^ *Current Entry: *//p')}
[ -f "$raiz/$actual" ] || { echo "No encuentro la entrada actual ($raiz/$actual). No se cambió nada."; exit 1; }
[ "$actual" != umbral-prueba-hz.conf ] || { echo "Ya estás en el arranque de prueba; reinicia primero."; exit 1; }
[ "$(grep -c '^options' "$raiz/$actual")" = 1 ] || { echo "La entrada $actual no tiene una sola línea de opciones. No se cambió nada."; exit 1; }
video=$(awk '$1 == "monitor" { printf " video=%s:%dx%d@%d", $2, $3, $4, $5 + 0.5 }' "${PANTALLAS:-/var/lib/umbral/casa/pantallas}")
[ -n "$video" ] || { echo "No sé qué monitores hay. No se cambió nada."; exit 1; }
sed -E "s/^(options.*[^ ]) *$/\1$video/; s/^title.*/title Prueba de umbral (consola a la frecuencia del escritorio)/" "$raiz/$actual" > "$prueba"
grep -qF "$video" "$prueba" || { rm -f "$prueba"; echo "No se pudo preparar. No se cambió nada."; exit 1; }
${BOOTCTL:-bootctl} set-oneshot umbral-prueba-hz.conf
echo "Listo: solo el próximo arranque usará$video"
