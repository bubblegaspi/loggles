"""greetd de mentira: el mismo protocolo, con la contraseña «prueba». No empieza ninguna sesión.

python3 -I pruebas/falso_greetd.py <enchufe> <programa> [argumentos]
"""
import json, os, socket, struct, subprocess, sys, threading, time

ruta = sys.argv[1]
if os.path.exists(ruta):
    os.unlink(ruta)
s = socket.socket(socket.AF_UNIX)
s.bind(ruta)
s.listen()
configurando = False
programada = None


def lee(c, n):
    b = b""
    while len(b) < n:
        x = c.recv(n - len(b))
        if not x:
            raise EOFError
        b += x
    return b


def contesta(m):
    global configurando, programada
    bien = {"type": "success"}
    match m["type"]:
        case "create_session" if configurando:
            return {"type": "error", "error_type": "error", "description": "a session is already being configured"}
        case "create_session":
            configurando = True
            return {"type": "auth_message", "auth_message_type": "secret", "auth_message": "Password: "}
        case "post_auth_message_response" if m.get("response") != "prueba":
            time.sleep(0.6)
            return {"type": "error", "error_type": "auth_error", "description": "pam_authenticate: AUTH_ERR"}
        case "start_session":
            programada = m
        case "cancel_session":
            configurando = False
    return bien


def atiende(c):
    try:
        while True:
            m = json.loads(lee(c, struct.unpack("=I", lee(c, 4))[0]))
            r = contesta(m)
            print("greetd:", m["type"], "->", r["type"], flush=True)
            d = json.dumps(r).encode()
            c.sendall(struct.pack("=I", len(d)) + d)
    except (EOFError, ConnectionError):
        pass


def escucha():
    while True:
        threading.Thread(target=atiende, args=(s.accept()[0],), daemon=True).start()


threading.Thread(target=escucha, daemon=True).start()
r = subprocess.run(sys.argv[2:], env={**os.environ, "GREETD_SOCK": ruta}).returncode
print("la pantalla terminó con", r, "; sesión pedida:", programada and programada["cmd"], flush=True)
