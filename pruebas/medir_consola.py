#!/usr/bin/env -S python3 -I
"""Mide en los monitores de verdad cuánto tarda Hyprland en abrirse y cerrarse, con varios ajustes.

Se ejecuta desde una consola de texto (Ctrl+Alt+F3), no desde el escritorio. Dura unos tres minutos.
El parón de NVIDIA sale al azar, así que cada ajuste se prueba ocho veces.
Abre y cierra un Hyprland propio, vacío y aparte; no toca la sesión que ya está abierta.
"""
import glob, os, random, shutil, signal, socket, subprocess, sys, tempfile, time

SALIDA = os.path.expanduser("~/.cache/loggles-medida.txt")
PANTALLAS = f"/var/lib/loggles/casas/{os.environ.get('SUDO_USER', os.environ.get('USER', ''))}/pantallas"


def usados():
    """Los monitores como los usa el escritorio: (nombre, modo, posición)."""
    try:
        lineas = [l.split() for l in open(PANTALLAS)]
    except OSError:
        sys.exit(f"Falta {PANTALLAS}: primero hay que instalar loggles y entrar una vez")
    return [(n, f"{w}x{h}@{float(hz):.2f}", f"{x}x{y}") for t, n, w, h, hz, x, y, *_ in (l for l in lineas if l and l[0] == "monitor")]


USADOS = usados()
NORMAL = [(n, "preferred", p) for n, _, p in USADOS]
# nombre: (monitores, ajustes de más, entorno de más, señal para cerrar)
PRUEBAS = {
    "como ahora": (USADOS, "", {}, signal.SIGTERM),
    "cierre brusco": (USADOS, "", {}, signal.SIGKILL),
    "cursor por software": (USADOS, "cursor = { no_hardware_cursors = 1 },", {}, signal.SIGKILL),
    "frecuencia preferida": (NORMAL, "", {}, signal.SIGKILL),
}


def pregunta(ruta, espera):
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(espera)
        s.connect(ruta)
        s.sendall(b"version")
        return bool(s.recv(64))


def cortes(desde):
    r = subprocess.run(["journalctl", "-k", "--no-pager", "-o", "cat", "--since", f"@{desde:.3f}"], capture_output=True, text=True)
    return r.stdout.count("Flip event timeout")


def prueba(nombre):
    monitores, ajustes, entorno, senal = PRUEBAS[nombre]
    # Corto: la ruta del enchufe de Hyprland no puede pasar de 107 letras.
    d = tempfile.mkdtemp(prefix="um-", dir="/tmp")
    try:
        config = os.path.join(d, "hypr.lua")
        with open(config, "w") as f:
            for n, modo, pos in monitores:
                f.write(f'hl.monitor({{ output = "{n}", mode = "{modo}", position = "{pos}", scale = "1" }})\n')
            f.write("hl.config({ " + ajustes + """ animations = { enabled = false }, debug = { disable_logs = false },
    misc = { disable_hyprland_logo = true, disable_splash_rendering = true, disable_watchdog_warning = true, disable_hyprland_guiutils_check = true },
    ecosystem = { no_update_news = true, no_donation_nag = true } })\n""")
        env = {k: v for k, v in os.environ.items() if k not in ("DBUS_SESSION_BUS_ADDRESS", "HYPRLAND_INSTANCE_SIGNATURE")}
        if "WAYLAND_DISPLAY" in env:  # solo en el ensayo, dentro de ventanas
            env["WAYLAND_DISPLAY"] = os.path.join(os.environ["XDG_RUNTIME_DIR"], env["WAYLAND_DISPLAY"])
        env.update(XDG_RUNTIME_DIR=d, HYPRLAND_NO_SD_VARS="1", HYPRLAND_NO_SD_TARGET="1", HYPRLAND_NO_SD_NOTIFY="1", **entorno)
        reloj, t0 = time.time(), time.monotonic()
        p = subprocess.Popen(["Hyprland", "--config", config], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            # Listo = la última vez que tardó en contestar; se da por estable tras 1,2 s respondiendo al momento (los parones van seguidos).
            listo = None
            while time.monotonic() - t0 < 15 and p.poll() is None:
                a = time.monotonic()
                try:
                    contesta = pregunta(glob.glob(d + "/hypr/*/.socket.sock")[0], 8)
                except (IndexError, OSError):
                    contesta = False
                b = time.monotonic()
                if not contesta or b - a > 0.15 or listo is None:
                    listo = b if contesta else None
                elif b - listo > 1.2:
                    break
                time.sleep(0.02)
            if p.poll() is not None:
                return f"{nombre:22} Hyprland se cerró solo ({p.returncode})"
            al_abrir = cortes(reloj)
            registro = "".join(open(f, errors="replace").read() for f in glob.glob(d + "/hypr/*/hyprland.log"))
            reloj, c = time.time(), time.monotonic()
            p.send_signal(senal)
            try:
                p.wait(12)
                cierre = f"{time.monotonic() - c:5.2f} s"
            except subprocess.TimeoutExpired:
                cierre = "más de 12 s"
            time.sleep(0.3)
            abre = f"{listo - t0:5.2f} s" if listo else "no respondió"
            return (f"{nombre:22} abre {abre} (cortes {al_abrir})   cierra {cierre} (cortes {cortes(reloj)})"
                    f"   modos {registro.count('drm: Modesetting')}, cancelados {registro.count('cancelled by modeset')}")
        finally:
            if p.poll() is None:
                p.kill()
                p.wait()
    finally:
        shutil.rmtree(d, ignore_errors=True)


def main():
    if os.environ.get("WAYLAND_DISPLAY") and "--ensayo" not in sys.argv:
        sys.exit("Esto se ejecuta desde una consola de texto: Ctrl+Alt+F3")
    nombres, vueltas = list(PRUEBAS), 1 if "--ensayo" in sys.argv else 8
    # En cada vuelta cambia el orden, para que no favorezca a ninguna.
    azar = random.Random(7)
    with open(SALIDA, "w") as f:
        for v in range(vueltas):
            azar.shuffle(nombres)
            for n in nombres:
                linea = prueba(n)
                print(f"{v + 1}/{vueltas} {linea}", flush=True)
                f.write(linea + "\n")
                f.flush()
                os.fsync(f.fileno())
    print("\nListo. Vuelve al escritorio con Ctrl+Alt+F1.")


main()
