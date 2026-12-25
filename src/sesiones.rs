//! Quién puede entrar, a qué, y lo que se eligió la última vez.

use lockles::idioma::t;
use std::collections::BTreeMap;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

pub const CARPETA: &str = "/var/lib/loggles";

/// Para las pruebas se puede cambiar de sitio.
pub fn carpeta() -> PathBuf {
    std::env::var_os("LOGGLES_CARPETA").map_or_else(|| CARPETA.into(), PathBuf::from)
}

/// Lo que la pantalla sabe de cada persona: su tema, sus fondos y sus opciones (ver `sincronizar`).
pub fn casa_de(usuario: &str) -> PathBuf {
    carpeta().join("casas").join(usuario)
}

/// La cuenta que ejecuta esto.
pub fn yo() -> String {
    // SAFETY: no recibe nada.
    let id = unsafe { libc::getuid() };
    let todos = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    let suyo = todos.lines().map(|l| l.split(':').collect::<Vec<_>>()).find(|c| c.get(2).and_then(|n| n.parse().ok()) == Some(id));
    // Las cuentas de red no están en ese archivo.
    suyo.map_or_else(|| std::env::var("USER").unwrap_or_default(), |c| c[0].to_owned())
}

/// Las cuentas de personas, en el orden en que se crearon.
pub fn usuarios() -> Vec<String> {
    let mut lista = leer_usuarios(&std::fs::read_to_string("/etc/passwd").unwrap_or_default());
    lista.sort();
    lista.into_iter().map(|(_, n)| n).collect()
}

fn leer_usuarios(passwd: &str) -> Vec<(u32, String)> {
    passwd
        .lines()
        .filter_map(|l| {
            let c: Vec<&str> = l.split(':').collect();
            let (nombre, id, concha) = (*c.first()?, c.get(2)?.parse().ok()?, *c.get(6)?);
            let persona = (1000..60000).contains(&id) && !concha.ends_with("/nologin") && !concha.ends_with("/false");
            persona.then(|| (id, nombre.to_owned()))
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sesion {
    /// El nombre de su archivo, que es con lo que la conocen los demás programas.
    pub id: String,
    pub nombre: String,
    programa: Vec<String>,
    escritorio: String,
}

impl Sesion {
    fn leer(id: &str, texto: &str) -> Option<Self> {
        let campo = |n: &str| {
            let dentro = texto.lines().skip_while(|l| l.trim() != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('['));
            dentro.filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == n).map(|(_, v)| v.trim().to_owned())
        };
        let si = |n: &str| campo(n).as_deref() == Some("true");
        if si("Hidden") || si("NoDisplay") {
            return None;
        }
        let programa = partir(&campo("Exec")?);
        if programa.is_empty() || !existe(&programa[0]) || campo("TryExec").is_some_and(|t| !existe(&t)) {
            return None;
        }
        let escritorio = campo("DesktopNames").unwrap_or_default().split(';').filter(|s| !s.is_empty()).collect::<Vec<_>>().join(":");
        Some(Self { id: id.into(), nombre: campo("Name").unwrap_or_else(|| id.into()), programa, escritorio })
    }

    /// Pasa por aquí mismo, para que reciba el entorno del usuario.
    pub fn orden(&self) -> Vec<String> {
        let yo = std::env::current_exe().map_or_else(|_| "loggles".into(), |p| p.to_string_lossy().into_owned());
        [yo, "--session".into()].into_iter().chain(self.programa.iter().cloned()).collect()
    }

    pub fn entorno(&self) -> Vec<String> {
        let mut e = vec!["XDG_SESSION_TYPE=wayland".into(), format!("XDG_SESSION_DESKTOP={}", self.id), format!("DESKTOP_SESSION={}", self.id)];
        if !self.escritorio.is_empty() {
            e.push(format!("XDG_CURRENT_DESKTOP={}", self.escritorio));
        }
        e
    }
}

pub fn sesiones() -> Vec<Sesion> {
    let mut lista: Vec<Sesion> = Vec::new();
    for carpeta in ["/usr/local/share/wayland-sessions", "/usr/share/wayland-sessions"] {
        for e in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
            let ruta = e.path();
            let (Some(id), true) = (ruta.file_stem().and_then(|s| s.to_str()), ruta.extension().is_some_and(|x| x == "desktop")) else { continue };
            // Una local tapa a la del paquete.
            if lista.iter().any(|s| s.id == id) {
                continue;
            }
            lista.extend(std::fs::read_to_string(&ruta).ok().and_then(|t| Sesion::leer(id, &t)));
        }
    }
    lista.sort_by_key(|s| s.nombre.to_lowercase());
    lista
}

/// Separa como lo haría una consola, y quita los `%U` y parecidos.
fn partir(orden: &str) -> Vec<String> {
    let (mut partes, mut actual, mut dentro, mut hay) = (Vec::new(), String::new(), None, false);
    let mut letras = orden.chars();
    while let Some(c) = letras.next() {
        match (c, dentro) {
            ('\\', _) => actual.extend(letras.next()),
            (c, Some(q)) if c == q => dentro = None,
            ('"' | '\'', None) => (dentro, hay) = (Some(c), true),
            (c, None) if c.is_whitespace() => {
                if hay || !actual.is_empty() {
                    partes.push(std::mem::take(&mut actual));
                }
                hay = false;
            }
            (c, _) => actual.push(c),
        }
    }
    if hay || !actual.is_empty() {
        partes.push(actual);
    }
    partes.retain(|p| !(p.len() == 2 && p.starts_with('%')));
    partes
}

pub fn hay_registro() -> bool {
    existe("systemd-cat") && Path::new("/run/systemd/journal/stdout").exists()
}

fn existe(programa: &str) -> bool {
    if programa.contains('/') {
        return Path::new(programa).is_file();
    }
    ["/usr/local/bin", "/usr/bin"].iter().any(|c| Path::new(c).join(programa).is_file())
}

/// La última vez: quién entró, y a qué sesión fue cada uno.
#[derive(Clone, Default)]
pub struct Memoria {
    pub ultimo: Option<String>,
    sesiones: BTreeMap<String, String>,
}

impl Memoria {
    fn archivo() -> PathBuf {
        carpeta().join("memoria/ultima")
    }

    pub fn leer() -> Self {
        Self::de_texto(&std::fs::read_to_string(Self::archivo()).unwrap_or_default())
    }

    fn de_texto(texto: &str) -> Self {
        let mut m = Self::default();
        for (nombre, valor) in texto.lines().filter_map(|l| l.split_once('=')) {
            match nombre.trim() {
                "ultimo" => m.ultimo = Some(valor.trim().into()),
                n => drop(n.strip_prefix("sesion.").map(|u| m.sesiones.insert(u.into(), valor.trim().into()))),
            }
        }
        m
    }

    fn a_texto(&self) -> String {
        let ultimo = self.ultimo.iter().map(|u| format!("ultimo = {u}\n"));
        ultimo.chain(self.sesiones.iter().map(|(u, s)| format!("sesion.{u} = {s}\n"))).collect()
    }

    /// Sin memoria de esa cuenta, Hyprland; si no está, la primera.
    pub fn sesion_de(&self, usuario: &str, hay: &[Sesion]) -> usize {
        let busca = |id: &str| hay.iter().position(|s| s.id == id);
        self.sesiones.get(usuario).and_then(|id| busca(id)).or_else(|| busca("hyprland")).unwrap_or(0)
    }

    pub fn guardar(usuario: &str, sesion: &str) {
        let mut m = Self::leer();
        m.ultimo = Some(usuario.into());
        m.sesiones.insert(usuario.into(), sesion.into());
        let (destino, temporal) = (Self::archivo(), Self::archivo().with_extension("tmp"));
        if let Err(e) = std::fs::write(&temporal, m.a_texto()).and_then(|()| std::fs::rename(&temporal, &destino)) {
            eprintln!("loggles: {}: {e}", t("no se pudo recordar la sesión", "could not remember the session"));
        }
    }
}

/// Ya como el usuario: completa el entorno con el de `systemd --user`, igual que GDM, y pasa a ser la sesión.
pub fn empezar(programa: &[String]) -> ExitCode {
    let Some(primero) = programa.first() else { return ExitCode::FAILURE };
    // SAFETY: todavía hay un solo hilo.
    unsafe {
        for (nombre, valor) in entorno_del_usuario() {
            std::env::set_var(nombre, valor);
        }
        if std::env::var_os("LANG").is_none() {
            let texto = std::fs::read_to_string("/etc/locale.conf").unwrap_or_default();
            for (nombre, valor) in texto.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('=')) {
                std::env::set_var(nombre.trim(), valor.trim().trim_matches('"'));
            }
        }
        for sobra in ["GREETD_SOCK", "LOGGLES_ANFITRION"] {
            std::env::remove_var(sobra);
        }
    }
    let _ = std::env::set_current_dir(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
    // Lo que escriba la sesión va al registro del sistema, no a la consola de texto.
    let etiqueta = Path::new(primero).file_name().map_or_else(|| "sesion".into(), |n| n.to_string_lossy().into_owned());
    let mut orden = Command::new(primero);
    orden.args(&programa[1..]);
    if hay_registro() {
        orden = Command::new("systemd-cat");
        orden.arg("-t").arg(etiqueta).arg("--").args(programa);
    }
    eprintln!("loggles: {primero}: {}", orden.exec());
    ExitCode::FAILURE
}

fn entorno_del_usuario() -> Vec<(String, String)> {
    let Ok(r) = Command::new("systemctl").args(["--user", "show-environment", "--output=json"]).output() else { return Vec::new() };
    let Ok(serde_json::Value::Object(mapa)) = serde_json::from_slice(&r.stdout) else { return Vec::new() };
    let uno = |(n, v): (String, serde_json::Value)| Some((n, v.as_str()?.to_owned()));
    mapa.into_iter().filter_map(uno).filter(|(n, _)| vale(n) && std::env::var_os(n).is_none()).collect()
}

/// Si quedó algo de una sesión anterior, no debe llegar a la nueva.
fn vale(nombre: &str) -> bool {
    let de_otra = ["DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "NIRI_SOCKET", "SWAYSOCK", "I3SOCK", "GNOME_SETUP_DISPLAY", "SESSION_MANAGER"];
    !(de_otra.contains(&nombre) || ["HYPRLAND_", "XDG_SESSION_", "XDG_CURRENT_", "DESKTOP_SESSION", "XDG_VTNR", "XDG_SEAT"].iter().any(|p| nombre.starts_with(p)))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn solo_personas() {
        let p = "root:x:0:0::/root:/bin/bash\nana:x:1001:1::/home/ana:/bin/zsh\nbot:x:1002:1::/:/usr/bin/nologin\nnobody:x:65534:1::/:/bin/sh\nrota";
        assert_eq!(leer_usuarios(p), [(1001, "ana".to_owned())]);
    }

    #[test]
    fn ordenes() {
        assert_eq!(partir("env A=1 sh -c 'uno dos' %U \"\" a\\ b"), ["env", "A=1", "sh", "-c", "uno dos", "", "a b"]);
        assert!(partir("  ").is_empty());
    }

    #[test]
    fn archivos_de_sesion() {
        let s = Sesion::leer("x", "[Desktop Entry]\nName=Equis\nName[es]=No\nExec=sh -c a\nDesktopNames=X;Y;\n[Otra]\nName=Mal").unwrap();
        assert_eq!((s.nombre.as_str(), s.escritorio.as_str()), ("Equis", "X:Y"));
        assert_eq!(Sesion::leer("x", "[Desktop Entry]\nName=A\nExec=no-existe-este-programa"), None);
        assert_eq!(Sesion::leer("x", "[Desktop Entry]\nName=A\nExec=sh\nNoDisplay=true"), None);
    }

    #[test]
    fn memoria_ida_y_vuelta() {
        let m = Memoria::de_texto("ultimo = ana\nsesion.ana = niri\nraro\n");
        assert_eq!(m.a_texto(), "ultimo = ana\nsesion.ana = niri\n");
        let s = |id: &str| Sesion { id: id.into(), nombre: id.into(), programa: vec![], escritorio: String::new() };
        let hay = [s("gnome"), s("hyprland"), s("niri")];
        assert_eq!((m.sesion_de("ana", &hay), m.sesion_de("otro", &hay), m.sesion_de("ana", &hay[..1])), (2, 1, 0));
    }

    #[test]
    fn no_hereda_la_sesion_anterior() {
        assert!(vale("XDG_DATA_DIRS") && vale("LANG") && vale("PATH"));
        assert!(!vale("WAYLAND_DISPLAY") && !vale("HYPRLAND_INSTANCE_SIGNATURE") && !vale("XDG_CURRENT_DESKTOP"));
    }
}
