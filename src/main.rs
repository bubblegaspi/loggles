//! loggles: pantalla de inicio de sesión. greetd la lanza y comprueba la contraseña; Hyprland pone los
//! monitores, y lo que se ve es la misma pantalla de `lockles`.

mod anfitrion;
mod greetd;
mod precarga;
mod sesiones;
mod sincronizar;

use lockles::acceso::{Acceso, Energia};
use lockles::{bloqueo, interfaz, proteger, vigilar};
use greetd::Greetd;
use sesiones::Memoria;
use std::process::{Command, ExitCode, Stdio};
use std::sync::Arc;
use std::time::Duration;

const AYUDA: &str = "\
loggles sincronizar        copia el fondo, los colores y las opciones de lockles a la pantalla de inicio
loggles probar [segundos]  la muestra sobre esta sesión; se quita sola (10 segundos si no se indica)

El resto lo usa greetd. Para instalarla: ./instalar.sh";

fn main() -> ExitCode {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    match argumentos.first().map(String::as_str) {
        None if std::env::var_os("GREETD_SOCK").is_some() => anfitrion::recibir(),
        Some("sincronizar") => contar(sincronizar::todo()),
        Some("precargar") => contar(precarga::todo()),
        Some("probar") => {
            let segundos = argumentos.get(1).map_or(Some(10.0), |s| s.parse().ok()).filter(|s| (0.1..600.0).contains(s));
            let Some(segundos) = segundos else { return ayuda() };
            proteger();
            std::process::exit(bloqueo::bloquear(Some(Duration::from_secs_f32(segundos)), Some(de_prueba())))
        }
        // Dentro de Hyprland: uno vigila y el otro es la pantalla.
        Some("--vigilar") => {
            let r = vigilar(&["--pantalla".into()]);
            // Solo se llega aquí si no se pudo mostrar: que el anfitrión pase al inicio de sesión de texto.
            anfitrion::avisar(libc::SIGUSR2);
            r
        }
        Some("--pantalla") => {
            proteger();
            std::process::exit(bloqueo::bloquear(None, Some(de_verdad())))
        }
        Some("--sesion") => sesiones::empezar(&argumentos[1..]),
        _ => ayuda(),
    }
}

fn contar(r: Result<(), String>) -> ExitCode {
    let Err(e) = r else { return ExitCode::SUCCESS };
    eprintln!("loggles: {e}");
    ExitCode::FAILURE
}

fn ayuda() -> ExitCode {
    eprintln!("{AYUDA}");
    ExitCode::FAILURE
}

fn de_verdad() -> Acceso {
    let (usuarios, sesiones) = (sesiones::usuarios(), sesiones::sesiones());
    let memoria = Memoria::leer();
    let usuario = usuarios.iter().position(|u| Some(u) == memoria.ultimo.as_ref()).unwrap_or(0);
    let puesta = {
        let (usuarios, sesiones, memoria) = (usuarios.clone(), sesiones.clone(), memoria);
        move |i: usize| usuarios.get(i).map_or(0, |u| memoria.sesion_de(u, &sesiones))
    };
    let nombres = usuarios.iter().map(|u| interfaz::con_mayuscula(u)).collect();
    let (sesion, visibles) = (puesta(usuario), sesiones.iter().map(|s| s.nombre.clone()).collect());
    let greetd = Greetd::default();
    Acceso {
        usuarios: nombres,
        usuario,
        sesiones: visibles,
        sesion,
        entrar: Arc::new(move |u, s, clave| {
            let usuario = usuarios.get(u).ok_or("No hay ningún usuario")?;
            let sesion = sesiones.get(s).ok_or("No hay ninguna sesión instalada")?;
            greetd.entrar(usuario, clave, &sesion.orden(), &sesion.entorno())?;
            Memoria::guardar(usuario, &sesion.id);
            Ok(())
        }),
        ultima: Box::new(puesta),
        energia,
        salir: Some(Box::new(|| anfitrion::avisar(libc::SIGUSR1))),
    }
}

/// Lo mismo, pero cualquier contraseña vale y no se apaga nada.
fn de_prueba() -> Acceso {
    Acceso {
        entrar: Arc::new(|_, _, _| {
            std::thread::sleep(Duration::from_millis(400));
            Ok(())
        }),
        energia: |_| {},
        salir: None,
        ..de_verdad()
    }
}

fn energia(que: Energia) {
    let orden = match que {
        Energia::Suspender => "suspend",
        Energia::Reiniciar => "reboot",
        Energia::Apagar => "poweroff",
    };
    match Command::new("systemctl").arg(orden).stdin(Stdio::null()).spawn() {
        // Que no quede sin recoger.
        Ok(mut p) => drop(std::thread::spawn(move || p.wait())),
        Err(e) => eprintln!("loggles: systemctl {orden}: {e}"),
    }
}
