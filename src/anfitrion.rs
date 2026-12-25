//! Lo que lanza greetd: levanta Hyprland con la pantalla dentro y lo cierra al entrar.
//!
//! Aquí no puede haber callejones sin salida: si Hyprland o la pantalla fallan varias veces, queda el inicio
//! de sesión de texto de greetd.

use crate::sesiones::{self, Memoria, carpeta, hay_registro, sesiones};
use crate::sincronizar::{Monitor, leer_pantallas};
use lockles::idioma::t;
use std::fmt::Write;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

const ANFITRION: &str = "LOGGLES_ANFITRION";
const INTENTOS: u32 = 3;
/// Si duró más que esto, la caída no fue al arrancar y se vuelve a contar.
const ARRANQUE: Duration = Duration::from_secs(20);

static SENAL: AtomicI32 = AtomicI32::new(0);

extern "C" fn anotar(cual: i32) {
    SENAL.store(cual, Ordering::Relaxed);
}

/// Desde la pantalla: SIGUSR1, ya se entró; SIGUSR2, no se pudo mostrar.
pub fn avisar(cual: i32) {
    let anfitrion = std::env::var(ANFITRION).ok().and_then(|p| p.parse::<i32>().ok()).filter(|&p| p > 1);
    if let Some(p) = anfitrion {
        // SAFETY: llamada simple.
        unsafe { libc::kill(p, cual) };
    }
}

/// Verdadero dentro de la pantalla de verdad, y no en una prueba sobre la sesión de alguien.
pub fn hay() -> bool {
    std::env::var_os(ANFITRION).is_some()
}

pub fn recibir() -> ExitCode {
    // SAFETY: todavía hay un solo hilo, y el manejador solo escribe un número.
    unsafe {
        for s in [libc::SIGUSR1, libc::SIGUSR2] {
            libc::signal(s, anotar as extern "C" fn(i32) as libc::sighandler_t);
        }
        std::env::set_var(ANFITRION, std::process::id().to_string());
        // La casa es una copia de lo que hace falta de la del último que entró (ver `sincronizar`), que aquí no se
        // puede leer. Al elegir a otro, la pantalla pasa a la suya.
        let usuarios = sesiones::usuarios();
        let quien = Memoria::leer().ultimo.filter(|u| usuarios.contains(u)).or(usuarios.first().cloned());
        std::env::set_var("HOME", sesiones::casa_de(&quien.unwrap_or_default()));
        // greetd no lo pone, y sin él Hyprland no encuentra sus propios programas y lo avisa en pantalla.
        if std::env::var_os("PATH").is_none() {
            std::env::set_var("PATH", "/usr/local/bin:/usr/bin");
        }
        std::env::set_var("__GL_SHADER_DISK_CACHE_PATH", carpeta().join("memoria"));
        if std::env::var_os("XDG_RUNTIME_DIR").is_none_or(|d| !Path::new(&d).is_dir()) {
            let propia = PathBuf::from(format!("/tmp/loggles-{}", libc::getuid()));
            let _ = std::fs::DirBuilder::new().mode(0o700).create(&propia);
            std::env::set_var("XDG_RUNTIME_DIR", propia);
        }
    }
    esperar_tarjeta();
    let mut fallos = 0;
    while fallos < INTENTOS {
        let inicio = Instant::now();
        match una_vez() {
            Ok(true) => return ExitCode::SUCCESS,
            Ok(false) => {}
            Err(e) => eprintln!("loggles: {e}"),
        }
        fallos = if inicio.elapsed() < ARRANQUE { fallos + 1 } else { 1 };
        std::thread::sleep(Duration::from_millis(500));
    }
    de_texto()
}

/// Verdadero si se entró.
fn una_vez() -> Result<bool, String> {
    SENAL.store(0, Ordering::Relaxed);
    let yo = std::env::current_exe().map_err(|e| e.to_string())?;
    let config = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default()).join("loggles.lua");
    std::fs::write(&config, configurar(&leer_pantallas(), &std::fs::read_to_string("/proc/cmdline").unwrap_or_default())).map_err(|e| format!("{}: {e}", config.display()))?;
    // Hyprland descarta lo que escriben los programas que lanza.
    let registro = if hay_registro() { "systemd-cat -t loggles " } else { "" };
    let mut orden = Command::new("Hyprland");
    // Con `--locked-cmd` nace bloqueado: no hay ningún momento en que se vea un escritorio.
    orden.arg("--config").arg(&config).arg("--locked-cmd").arg(format!("{registro}'{}' --watch", yo.display()));
    // SAFETY: prctl se puede llamar entre fork y exec.
    unsafe {
        orden.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let mut hyprland = orden.spawn().map_err(|e| format!("Hyprland: {e}"))?;
    loop {
        if let Some(e) = hyprland.try_wait().map_err(|e| e.to_string())? {
            // Pudo cerrarse justo al entrar.
            return if SENAL.load(Ordering::Relaxed) == libc::SIGUSR1 { Ok(true) } else { Err(format!("{}: {e}", t("Hyprland terminó", "Hyprland ended"))) };
        }
        match SENAL.load(Ordering::Relaxed) {
            0 => std::thread::sleep(Duration::from_millis(15)),
            s => {
                // De golpe: si Hyprland apaga los monitores por su cuenta, NVIDIA puede tardar 3 segundos en soltarlos.
                let _ = hyprland.kill();
                let _ = hyprland.wait();
                return if s == libc::SIGUSR1 { Ok(true) } else { Err(t("la pantalla no se pudo mostrar", "the screen could not be shown").into()) };
            }
        }
    }
}

/// El inicio de sesión de texto que trae greetd.
fn de_texto() -> ExitCode {
    eprintln!("loggles: {}", t("no se pudo mostrar la pantalla; queda el inicio de sesión de texto", "the screen could not be shown; falling back to the text login"));
    let todas = sesiones();
    let sesion = todas.iter().find(|s| s.id == "hyprland").or(todas.first());
    let orden = sesion.map_or_else(|| "/bin/sh".into(), |s| s.orden().iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(" "));
    // Escribe en la consola, no en el registro.
    let mut texto = Command::new("agreety");
    if let Ok(consola) = std::fs::File::options().read(true).write(true).open("/dev/tty")
        && let (Ok(a), Ok(b)) = (consola.try_clone(), consola.try_clone())
    {
        texto.stdin(consola).stdout(a).stderr(b);
    }
    eprintln!("loggles: agreety: {}", texto.arg("--cmd").arg(orden).exec());
    ExitCode::FAILURE
}

/// Al encender, el controlador de la tarjeta puede cargar después que greetd.
fn esperar_tarjeta() {
    let inicio = Instant::now();
    let lista = || {
        std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten().any(|e| {
            let nombre = e.file_name().to_string_lossy().into_owned();
            let tarjeta = nombre.strip_prefix("card").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
            let controlador = std::fs::read_link(e.path().join("device/driver")).unwrap_or_default();
            // La provisional del arranque desaparece en cuanto llega la de verdad.
            tarjeta && !controlador.ends_with("simple-framebuffer") && Path::new("/dev/dri").join(&nombre).exists()
        })
    };
    while !lista() && inicio.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Los monitores colocados como en la sesión del usuario, pero sin sacarlos de la frecuencia de la consola:
/// con NVIDIA, cada cambio puede congelar la imagen 3 segundos. La consola usa la preferida del monitor,
/// salvo que el kernel arranque con `video=<monitor>:<modo>`.
fn configurar(p: &(Vec<Monitor>, String), kernel: &str) -> String {
    let mut t = String::from("hl.monitor({ output = \"\", mode = \"preferred\", position = \"auto\", scale = \"auto\" })\n");
    for m in &p.0 {
        let fijado = kernel.split_whitespace().any(|o| o.strip_prefix("video=").and_then(|o| o.split_once(':')).is_some_and(|o| o.0 == m.nombre));
        let modo = if fijado { format!("{}x{}@{:.2}", m.ancho, m.alto, m.hercios) } else { "preferred".into() };
        let _ = writeln!(
            t,
            "hl.monitor({{ output = \"{}\", mode = \"{modo}\", position = \"{}x{}\", scale = \"{}\", transform = {} }})",
            m.nombre, m.x, m.y, m.escala, m.giro
        );
    }
    let _ = writeln!(
        t,
        "hl.config({{ animations = {{ enabled = false }}, input = {{ {} }},
    misc = {{ disable_hyprland_logo = true, disable_splash_rendering = true, disable_watchdog_warning = true, disable_hyprland_guiutils_check = true, background_color = \"rgb(000000)\", allow_session_lock_restore = true }},
    ecosystem = {{ no_update_news = true, no_donation_nag = true }} }})",
        p.1
    );
    t
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_frecuencia_sigue_a_la_consola() {
        let m = |nombre: &str, hercios| Monitor { nombre: nombre.into(), ancho: 1920, alto: 1080, hercios, x: 0, y: 0, escala: 1.0, giro: 0 };
        let p = (vec![m("DP-3", 239.998), m("DP-1", 143.981)], String::new());
        assert!(!configurar(&p, "quiet rw").contains('@'));
        let t = configurar(&p, "quiet video=DP-3:1920x1080@240 rw");
        assert!(t.contains(r#"output = "DP-3", mode = "1920x1080@240.00""#), "{t}");
        assert!(t.contains(r#"output = "DP-1", mode = "preferred""#), "{t}");
    }
}
