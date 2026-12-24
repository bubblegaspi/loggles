//! Lo que lanza greetd: levanta Hyprland con la pantalla dentro y lo cierra al entrar.
//!
//! Aquí no puede haber callejones sin salida: si Hyprland o la pantalla fallan varias veces, queda el inicio
//! de sesión de texto de greetd.

use crate::sesiones::{carpeta, hay_registro, sesiones};
use crate::sincronizar::{Monitor, leer_pantallas};
use std::fmt::Write;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

const ANFITRION: &str = "UMBRAL_ANFITRION";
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

pub fn recibir() -> ExitCode {
    // SAFETY: todavía hay un solo hilo, y el manejador solo escribe un número.
    unsafe {
        for s in [libc::SIGUSR1, libc::SIGUSR2] {
            libc::signal(s, anotar as extern "C" fn(i32) as libc::sighandler_t);
        }
        std::env::set_var(ANFITRION, std::process::id().to_string());
        // La casa es una copia de lo que hace falta de la del usuario (ver `sincronizar`), que aquí no se puede leer.
        std::env::set_var("HOME", carpeta().join("casa"));
        // greetd no lo pone, y sin él Hyprland no encuentra sus propios programas y lo avisa en pantalla.
        if std::env::var_os("PATH").is_none() {
            std::env::set_var("PATH", "/usr/local/bin:/usr/bin");
        }
        std::env::set_var("__GL_SHADER_DISK_CACHE_PATH", carpeta().join("memoria"));
        if std::env::var_os("XDG_RUNTIME_DIR").is_none_or(|d| !Path::new(&d).is_dir()) {
            let propia = PathBuf::from(format!("/tmp/umbral-{}", libc::getuid()));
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
            Err(e) => eprintln!("umbral: {e}"),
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
    let config = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default()).join("umbral.lua");
    std::fs::write(&config, configurar(&leer_pantallas())).map_err(|e| format!("{}: {e}", config.display()))?;
    // Hyprland descarta lo que escriben los programas que lanza.
    let registro = if hay_registro() { "systemd-cat -t umbral " } else { "" };
    let mut orden = Command::new("Hyprland");
    // Con `--locked-cmd` nace bloqueado: no hay ningún momento en que se vea un escritorio.
    orden.arg("--config").arg(&config).arg("--locked-cmd").arg(format!("{registro}'{}' --vigilar", yo.display()));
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
            return if SENAL.load(Ordering::Relaxed) == libc::SIGUSR1 { Ok(true) } else { Err(format!("Hyprland terminó: {e}")) };
        }
        match SENAL.load(Ordering::Relaxed) {
            0 => std::thread::sleep(Duration::from_millis(15)),
            s => {
                // La pantalla ya no dibuja. Con un cuadro todavía en camino, NVIDIA tarda 3 segundos en soltar el monitor.
                std::thread::sleep(Duration::from_millis(80));
                cerrar(&mut hyprland);
                return if s == libc::SIGUSR1 { Ok(true) } else { Err("la pantalla no se pudo mostrar".into()) };
            }
        }
    }
}

fn cerrar(p: &mut Child) {
    // SAFETY: el proceso es nuestro y no se ha recogido todavía.
    unsafe { libc::kill(p.id() as i32, libc::SIGTERM) };
    let inicio = Instant::now();
    while inicio.elapsed() < Duration::from_millis(3500) {
        if !matches!(p.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = p.kill();
    let _ = p.wait();
}

/// El inicio de sesión de texto que trae greetd.
fn de_texto() -> ExitCode {
    eprintln!("umbral: no se pudo mostrar la pantalla; queda el inicio de sesión de texto");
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
    eprintln!("umbral: agreety: {}", texto.arg("--cmd").arg(orden).exec());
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

/// Los monitores como en la sesión del usuario, para que no cambien de modo al entrar.
fn configurar(p: &(Vec<Monitor>, String)) -> String {
    let mut t = String::from("hl.monitor({ output = \"\", mode = \"preferred\", position = \"auto\", scale = \"1\" })\n");
    for m in &p.0 {
        let _ = writeln!(
            t,
            "hl.monitor({{ output = \"{}\", mode = \"{}x{}@{:.2}\", position = \"{}x{}\", scale = \"{}\", transform = {} }})",
            m.nombre, m.ancho, m.alto, m.hercios, m.x, m.y, m.escala, m.giro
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
