//! loggles: pantalla de inicio de sesión. greetd la lanza y comprueba la contraseña; Hyprland pone los
//! monitores, y lo que se ve es la misma pantalla de `lockles`.

mod anfitrion;
mod greetd;
mod precarga;
mod sesiones;
mod sincronizar;

use lockles::acceso::{Acceso, energia};
use lockles::idioma::t;
use lockles::{bloqueo, interfaz, proteger, tema, vigilar};
use greetd::Greetd;
use sesiones::Memoria;
use std::process::{Command, ExitCode, Stdio};
use std::sync::Arc;
use std::time::Duration;

fn texto_de_ayuda() -> &'static str {
    t(
        "\
loggles test [segundos]  la muestra sobre esta sesión; se quita sola (10 segundos si no se indica)
loggles sync             copia tu fondo, tus colores y tus opciones de lockles a la pantalla de inicio
loggles preload          lo usa loggles-precarga.service: lee por adelantado lo que abrirá tu escritorio

El resto lo usa greetd. Para instalarla: sudo ./instalar.sh",
        "\
loggles test [seconds]   shows it over this session; it goes away by itself (10 seconds by default)
loggles sync             copies your wallpaper, colours and lockles settings to the login screen
loggles preload          used by loggles-precarga.service: reads in advance what your desktop will open

greetd uses the rest. To install it: sudo ./instalar.sh",
    )
}

fn main() -> ExitCode {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    match argumentos.first().map(String::as_str) {
        None if std::env::var_os("GREETD_SOCK").is_some() => anfitrion::recibir(),
        Some("sync") => contar(sincronizar::todo()),
        Some("preload") => contar(precarga::todo()),
        Some("test") => {
            let segundos = argumentos.get(1).map_or(Some(10.0), |s| s.parse().ok()).filter(|s| (0.1..600.0).contains(s));
            let Some(segundos) = segundos else { return ayuda() };
            proteger();
            std::process::exit(bloqueo::bloquear(Some(Duration::from_secs_f32(segundos)), false, Some(de_prueba())))
        }
        // Dentro de Hyprland: uno vigila y el otro es la pantalla.
        Some("--watch") => {
            let r = vigilar(&["--screen".into()]);
            // Solo se llega aquí si no se pudo mostrar: que el anfitrión pase al inicio de sesión de texto.
            anfitrion::avisar(libc::SIGUSR2);
            r
        }
        Some("--screen") => {
            proteger();
            std::process::exit(bloqueo::bloquear(None, false, Some(de_verdad())))
        }
        Some("--session") => sesiones::empezar(&argumentos[1..]),
        Some("help" | "--help" | "-h") => {
            println!("{}", texto_de_ayuda());
            ExitCode::SUCCESS
        }
        _ => ayuda(),
    }
}

fn contar(r: Result<(), String>) -> ExitCode {
    let Err(e) = r else { return ExitCode::SUCCESS };
    eprintln!("loggles: {e}");
    ExitCode::FAILURE
}

fn ayuda() -> ExitCode {
    eprintln!("{}", texto_de_ayuda());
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
    let personas = usuarios.clone();
    Acceso {
        usuarios: nombres,
        usuario,
        sesiones: visibles,
        sesion,
        entrar: Arc::new(move |u, s, clave| {
            let usuario = usuarios.get(u).ok_or(t("No hay ningún usuario", "There are no users"))?;
            let sesion = sesiones.get(s).ok_or(t("No hay ninguna sesión instalada", "There are no sessions installed"))?;
            greetd.entrar(usuario, clave, &sesion.orden(), &sesion.entorno())?;
            Memoria::guardar(usuario, &sesion.id);
            Ok(())
        }),
        ultima: Box::new(puesta),
        al_elegir: Box::new(move |i| {
            tema::mudar(sesiones::casa_de(&personas[i]));
            // Cada uno escribe su contraseña con su teclado.
            if anfitrion::hay()
                && let Some(teclado) = sincronizar::teclado_de(&personas[i])
            {
                let r = Command::new("hyprctl").args(["eval", &teclado]).stdout(Stdio::null()).status();
                if let Err(e) = r {
                    eprintln!("loggles: hyprctl: {e}");
                }
            }
        }),
        energia,
        salir: Some(Box::new(|| anfitrion::avisar(libc::SIGUSR1))),
    }
}

/// Lo mismo, pero cualquier contraseña vale y no se apaga nada. Empieza por quien la prueba.
fn de_prueba() -> Acceso {
    let (de_verdad, usuarios, yo) = (de_verdad(), sesiones::usuarios(), sesiones::yo());
    let (usuario, mia) = (usuarios.iter().position(|u| *u == yo).unwrap_or(0), tema::casa());
    Acceso {
        usuario,
        sesion: (de_verdad.ultima)(usuario),
        entrar: Arc::new(|_, _, _| {
            std::thread::sleep(Duration::from_millis(400));
            Ok(())
        }),
        al_elegir: Box::new(move |i| tema::mudar(if usuarios[i] == yo { mia.clone() } else { sesiones::casa_de(&usuarios[i]) })),
        energia: |_| {},
        salir: None,
        ..de_verdad
    }
}
