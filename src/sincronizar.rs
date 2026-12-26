//! Copia a `/var/lib/loggles/casas/<usuario>` lo que la pantalla necesita de cada uno: la cuenta que la muestra
//! no puede leer sus carpetas. Allí queda con la misma forma que en la casa, así que lockles lo lee sin saber nada.

use crate::precarga::sesion_abierta;
use crate::sesiones::{casa_de, usuarios, yo};
use lockles::idioma::t;
use lockles::opciones::Opciones;
use lockles::tema::{self, Fondos, casa};
use std::io::{Error, ErrorKind};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

pub fn todo() -> Result<(), String> {
    let destino = casa_de(&yo());
    if !destino.is_dir() {
        let falta = t("primero hay que instalarla (sudo ./instalar.sh)", "install it first (sudo ./instalar.sh)");
        return Err(format!("{}: {falta}", destino.display()));
    }
    esperar_sesion();
    avisar_si_es_vieja();
    let falla = |que: &'static str| move |e: Error| format!("{que}: {e}");
    let mut opciones = Opciones::leer();
    // Antes de preparar los fondos: con paralaje miden más.
    opciones.para_entrar();
    let mut copias = Copias { carpeta: destino.join("fondos"), usadas: Vec::new() };

    // ---- fondos
    let mut paredes = String::new();
    for (cual, lista) in [("wall", tema::fondos()), ("video", tema::videos())] {
        paredes += &lista_de(&mut copias, cual, lista);
    }
    for ruta in opciones.fondos.values_mut() {
        if let Ok(copia) = copias.traer(ruta) {
            *ruta = copia;
        }
    }
    escribir(&destino.join(".config/hypr/hyprlock-wallpapers.conf"), &paredes).map_err(falla(t("fondos", "wallpapers")))?;

    // ---- tipografías que solo están en la casa del usuario
    let mut letras = Copias { carpeta: destino.join(".local/share/fonts"), usadas: Vec::new() };
    for familia in [&opciones.letra, &opciones.letra_reloj] {
        for ruta in archivos_de(familia) {
            let _ = letras.traer(&ruta);
        }
    }
    letras.limpiar();

    // ---- colores, opciones y monitores
    let colores = std::fs::read_to_string(casa().join(".cache/osd-theme/hyprlock-colors.conf")).unwrap_or_default();
    escribir(&destino.join(".cache/osd-theme/hyprlock-colors.conf"), &colores).map_err(falla(t("colores", "colours")))?;
    if let Some(p) = pantallas_de_ahora() {
        escribir(&destino.join("pantallas"), &p).map_err(falla(t("monitores", "monitors")))?;
    }

    // Lo demás ya es de lockles: guarda las opciones y prepara los fondos, pero en la otra casa.
    // SAFETY: todavía hay un solo hilo.
    unsafe { std::env::set_var("HOME", &destino) };
    opciones.guardar().map_err(falla(t("opciones", "settings")))?;
    let listos = lockles::preparar() == ExitCode::SUCCESS;
    copias.limpiar();
    if listos { Ok(()) } else { Err(t("algún fondo no se pudo preparar", "some wallpaper could not be prepared").into()) }
}

/// El servicio puede empezar antes que el escritorio, y con un entorno que todavía no lo nombra.
fn esperar_sesion() {
    let carpeta = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default());
    let vale = |variable: &str, donde: &Path| std::env::var_os(variable).is_some_and(|v| donde.join(v).exists());
    if !vale("WAYLAND_DISPLAY", &carpeta) {
        let enchufe = loop {
            if let Some((_, nombre)) = sesion_abierta() {
                break nombre;
            }
            std::thread::sleep(Duration::from_secs(2));
        };
        std::thread::sleep(Duration::from_secs(3));
        // SAFETY: todavía hay un solo hilo.
        unsafe { std::env::set_var("WAYLAND_DISPLAY", enchufe) };
    }
    let hypr = carpeta.join("hypr");
    if !vale("HYPRLAND_INSTANCE_SIGNATURE", &hypr) {
        let abiertos = std::fs::read_dir(hypr).into_iter().flatten().flatten().filter(|e| e.path().join(".socket.sock").exists());
        if let Some(e) = abiertos.max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok()) {
            // SAFETY: igual.
            unsafe { std::env::set_var("HYPRLAND_INSTANCE_SIGNATURE", e.file_name()) };
        }
    }
}

/// lockles va dentro de loggles: al actualizarlo, aquí sigue el de antes hasta que se vuelva a instalar.
/// Se avisa una vez por versión.
fn avisar_si_es_vieja() {
    let propio = casa().join(".local/bin/lockles");
    let programa = if propio.is_file() { propio } else { "lockles".into() };
    let Ok(r) = Command::new(programa).arg("--build").stderr(Stdio::null()).output() else { return };
    let suya = String::from_utf8_lossy(&r.stdout).trim().to_owned();
    // Uno anterior a `--build` no contesta.
    if !r.status.success() || suya.len() != lockles::HUELLA.len() || suya == lockles::HUELLA {
        return;
    }
    let que = t("La pantalla de inicio de sesión lleva otra versión de lockles", "The login screen has another version of lockles");
    let fuente = env!("CARGO_MANIFEST_DIR");
    let como = format!("{}:\ncd {fuente} && cargo build --release && sudo ./instalar.sh", t("Para ponerla al día", "To update it"));
    eprintln!("loggles: {que}. {como}");
    let (apunte, version) = (casa().join(".cache/loggles/avisado"), format!("{} {suya}\n", lockles::HUELLA));
    if std::fs::read_to_string(&apunte).is_ok_and(|a| a == version) {
        return;
    }
    let bien = Command::new("notify-send").args(["--app-name=loggles", "--icon=system-software-update", que, &como]).status();
    if bien.is_ok_and(|b| b.success()) {
        let _ = escribir(&apunte, &version);
    }
}

fn lista_de(copias: &mut Copias, cual: &str, lista: Fondos) -> String {
    let mut texto = String::new();
    for (monitor, ruta) in lista {
        match copias.traer(&ruta) {
            Ok(copia) => texto += &format!("${cual}_{monitor} = {}\n", copia.display().to_string().replace('#', "##")),
            Err(e) => eprintln!("loggles: {}: {e}", ruta.display()),
        }
    }
    texto
}

struct Copias {
    carpeta: PathBuf,
    usadas: Vec<PathBuf>,
}

impl Copias {
    /// El nombre depende del contenido (por su fecha y medida): lo que no cambió no se copia otra vez.
    fn traer(&mut self, ruta: &Path) -> std::io::Result<PathBuf> {
        let datos = std::fs::metadata(ruta)?;
        if !datos.is_file() {
            return Err(Error::new(ErrorKind::InvalidInput, t("no es un archivo", "not a file")));
        }
        let huella = sha1_smol::Sha1::from(format!("{}|{:?}|{}", ruta.display(), datos.modified()?, datos.len())).digest().to_string();
        let fin = ruta.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let destino = self.carpeta.join(format!("{}{fin}", &huella[..16]));
        if !std::fs::metadata(&destino).is_ok_and(|d| d.len() == datos.len()) {
            std::fs::create_dir_all(&self.carpeta)?;
            let temporal = destino.with_extension(format!("tmp{}", std::process::id()));
            std::fs::copy(ruta, &temporal)?;
            // `copy` también copia los permisos, y la otra cuenta tiene que poder leerlo.
            std::fs::set_permissions(&temporal, std::fs::Permissions::from_mode(0o640))?;
            std::fs::rename(&temporal, &destino)?;
        }
        self.usadas.push(destino.clone());
        Ok(destino)
    }

    /// Quita las copias que ya no se usan. En esta carpeta no hay otra cosa.
    fn limpiar(&self) {
        for e in std::fs::read_dir(&self.carpeta).into_iter().flatten().flatten() {
            if !self.usadas.contains(&e.path()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// Los archivos de una tipografía que el sistema no tiene para todos.
fn archivos_de(familia: &str) -> Vec<PathBuf> {
    if familia.is_empty() {
        return Vec::new();
    }
    let Ok(r) = Command::new("fc-list").args(["-f", "%{family}\t%{file}\n"]).output() else { return Vec::new() };
    String::from_utf8_lossy(&r.stdout)
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(f, _)| f.split(',').any(|f| f.trim().replace('\\', "").eq_ignore_ascii_case(familia)))
        .map(|(_, r)| PathBuf::from(r))
        .filter(|r| r.starts_with(casa()))
        .collect()
}

fn escribir(destino: &Path, texto: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(destino.parent().unwrap_or(Path::new("/")))?;
    let temporal = destino.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&temporal, texto)?;
    std::fs::rename(temporal, destino)
}

#[derive(Debug, PartialEq)]
pub struct Monitor {
    pub nombre: String,
    pub ancho: u32,
    pub alto: u32,
    pub hercios: f32,
    pub x: i32,
    pub y: i32,
    pub escala: f32,
    pub giro: u32,
}

/// Una línea por monitor y otra por cada ajuste del teclado, sacadas del Hyprland que está abierto.
fn pantallas_de_ahora() -> Option<String> {
    let pedir = |a: &[&str]| Some(String::from_utf8_lossy(&Command::new("hyprctl").args(a).output().ok()?.stdout).into_owned());
    let lista: serde_json::Value = serde_json::from_str(&pedir(&["monitors", "-j"])?).ok()?;
    let mut texto = String::new();
    for m in lista.as_array().filter(|l| !l.is_empty())? {
        let n = |c: &str| m[c].as_f64().unwrap_or_default();
        let nombre = m["name"].as_str()?;
        texto += &format!("monitor {nombre} {} {} {} {} {} {} {}\n", n("width"), n("height"), n("refreshRate"), n("x"), n("y"), n("scale"), n("transform"));
    }
    for cual in TECLADO {
        let valor = pedir(&["getoption", &format!("input:{cual}")]).unwrap_or_default();
        let valor = valor.lines().find_map(|l| l.strip_prefix("str:")).map(str::trim).unwrap_or_default();
        if !valor.is_empty() && valor != "[[EMPTY]]" {
            texto += &format!("{cual} {valor}\n");
        }
    }
    Some(texto)
}

const TECLADO: [&str; 4] = ["kb_layout", "kb_variant", "kb_model", "kb_options"];

/// Los monitores y los ajustes del teclado, ya como los quiere la configuración de Hyprland. Los monitores son
/// del equipo: quien todavía no los tiene apuntados usa los de otro.
pub fn leer_pantallas() -> (Vec<Monitor>, String) {
    let leer = |c: PathBuf| std::fs::read_to_string(c.join("pantallas")).ok();
    entender(&leer(casa()).or_else(|| usuarios().iter().find_map(|u| leer(casa_de(u)))).unwrap_or_default())
}

/// El teclado de una persona, para ponerlo al elegirla. También dice lo que no usa, para quitar lo de la anterior.
pub fn teclado_de(usuario: &str) -> Option<String> {
    let suyo = entender(&std::fs::read_to_string(casa_de(usuario).join("pantallas")).ok()?).1;
    let nada = TECLADO.map(|c| format!("{c} = \"\"")).join(", ");
    (!suyo.is_empty()).then(|| format!("hl.config({{ input = {{ {nada} }} }}) hl.config({{ input = {{ {suyo} }} }})"))
}

/// El archivo es del usuario y esto acaba en un programa de Lua que corre otra cuenta: solo pasa lo que se
/// entiende del todo.
fn entender(texto: &str) -> (Vec<Monitor>, String) {
    let (mut monitores, mut teclado) = (Vec::new(), Vec::new());
    let limpio = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_,:+()".contains(c));
    for linea in texto.lines() {
        let partes: Vec<&str> = linea.split_whitespace().collect();
        match partes[..] {
            ["monitor", nombre, ancho, alto, hercios, x, y, escala, giro] if limpio(nombre) => {
                let m = (|| {
                    Some(Monitor {
                        nombre: nombre.into(),
                        ancho: ancho.parse().ok()?,
                        alto: alto.parse().ok()?,
                        hercios: hercios.parse().ok().filter(|h: &f32| (1.0..2000.0).contains(h))?,
                        x: x.parse().ok()?,
                        y: y.parse().ok()?,
                        escala: escala.parse().ok().filter(|e: &f32| (0.25..10.0).contains(e))?,
                        giro: giro.parse().ok().filter(|g| *g < 8)?,
                    })
                })();
                monitores.extend(m);
            }
            [cual, valor] if TECLADO.contains(&cual) && limpio(valor) => teclado.push(format!("{cual} = \"{valor}\"")),
            _ => {}
        }
    }
    (monitores, teclado.join(", "))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn pantallas() {
        let (m, t) = entender("monitor DP-3 1920 1080 239.998 0 0 1 0\nmonitor DP-1 1920 1080 143.981 -1920 0 1.25 3\nkb_layout es,us\nkb_options grp:alt_shift_toggle\n");
        assert_eq!((m.len(), m[1].x, m[1].giro), (2, -1920, 3));
        assert_eq!(t, "kb_layout = \"es,us\", kb_options = \"grp:alt_shift_toggle\"");
    }

    #[test]
    fn nada_raro_llega_a_lua() {
        let (m, t) = entender("monitor \"})os.exit() 1 1 60 0 0 1 0\nmonitor DP-1 1 1 NaN 0 0 1 0\nmonitor DP-1 1 1 60 0 0 inf 0\nkb_layout es\"}os.exit()\nkb_otro es\n");
        assert_eq!((m, t.as_str()), (vec![], ""));
    }
}
