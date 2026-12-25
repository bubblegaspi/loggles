//! Mientras se escribe la contraseña el disco no hace nada: se aprovecha para traer a la memoria lo que el
//! escritorio usó la última vez. Sin esto, todos los programas lo piden a la vez justo al entrar.
//!
//! Lo ejecuta un servicio del usuario que empieza con el equipo: lee la lista, espera a que haya una sesión
//! y, cuando ya se abrió todo, apunta la lista para la próxima vez.

use lockles::idioma::t;
use lockles::tema::casa;
use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Error;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// Se apunta por bloques, no por páginas: leer trozos sueltos no es más rápido.
const BLOQUE: u64 = 128 * 1024;
/// El kernel recorta sin avisar las peticiones grandes, según el disco.
const PETICION: u64 = BLOQUE;
/// Cuánto se sigue apuntando después de entrar.
const ASENTARSE: Duration = Duration::from_secs(25);
const TOPE: u64 = 2 << 30;
const FUERA: [&str; 6] = ["/dev/", "/proc/", "/run/", "/sys/", "/tmp/", "/memfd:"];

type Lista = Vec<(PathBuf, BTreeSet<u64>)>;

pub fn todo() -> Result<(), String> {
    let archivo = casa().join(".cache/loggles/precarga");
    if let Ok(texto) = fs::read_to_string(&archivo) {
        let inicio = Instant::now();
        let bytes = leer(&entender(&texto), TOPE.min(memoria_libre() / 2));
        eprintln!("loggles: {} MB {} {:.1} s", bytes / 1_000_000, t("leídos antes de entrar, en", "read before logging in, in"), inicio.elapsed().as_secs_f32());
    }
    let entrada = loop {
        if let Some((cuando, _)) = sesion_abierta() {
            break cuando;
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    // Varias veces: algo pudo abrirse al entrar y cerrarse enseguida.
    let mut lista = Lista::new();
    loop {
        let falta = ASENTARSE.saturating_sub(entrada.elapsed().unwrap_or_default());
        std::thread::sleep(falta.min(ASENTARSE / 5));
        juntar(&mut lista, apuntar(entrada + ASENTARSE).map_err(|e| e.to_string())?);
        // Cada vez, por si se apaga antes de terminar; pero sin perder la lista anterior por una a medias.
        if falta.is_zero() || !archivo.exists() {
            guardar(&archivo, &lista)?;
        } else {
            let mut suma = entender(&fs::read_to_string(&archivo).unwrap_or_default());
            juntar(&mut suma, lista.clone());
            guardar(&archivo, &suma)?;
        }
        if falta.is_zero() {
            return Ok(());
        }
    }
}

fn guardar(archivo: &Path, lista: &Lista) -> Result<(), String> {
    if lista.is_empty() {
        return Err(t("no se pudo ver qué usa la sesión", "could not see what the session uses").into());
    }
    let temporal = archivo.with_extension("tmp");
    fs::create_dir_all(archivo.parent().unwrap_or(Path::new("/")))
        .and_then(|()| fs::write(&temporal, escribir(lista)))
        .and_then(|()| fs::rename(&temporal, archivo))
        .map_err(|e| format!("{}: {e}", archivo.display()))
}

/// Cuándo apareció el escritorio, y el nombre de su enchufe.
pub fn sesion_abierta() -> Option<(SystemTime, OsString)> {
    let carpeta = std::env::var_os("XDG_RUNTIME_DIR")?;
    let mut fechas: Vec<_> = fs::read_dir(carpeta)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().strip_prefix("wayland-").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit())))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.file_name())))
        .collect();
    fechas.sort();
    fechas.into_iter().next()
}

fn memoria_libre() -> u64 {
    let texto = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let linea = texto.lines().find_map(|l| l.strip_prefix("MemAvailable:")).unwrap_or_default();
    linea.split_whitespace().next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0) * 1024
}

// ---- leer

/// Pide los bloques al sistema, en el orden de la lista. Devuelve cuánto pidió.
fn leer(lista: &Lista, tope: u64) -> u64 {
    let (siguiente, total) = (AtomicUsize::new(0), AtomicU64::new(0));
    let uno = || {
        while let Some((ruta, bloques)) = lista.get(siguiente.fetch_add(1, Ordering::Relaxed)) {
            // Sin bloquearse si ahora hay ahí algo que no es un archivo.
            let Ok(f) = File::options().read(true).custom_flags(libc::O_NONBLOCK).open(ruta) else { continue };
            if !f.metadata().is_ok_and(|m| m.is_file()) {
                continue;
            }
            for (desde, largo) in tramos(bloques) {
                if total.fetch_add(largo, Ordering::Relaxed) + largo > tope {
                    return;
                }
                for d in (desde..desde + largo).step_by(PETICION as usize) {
                    // SAFETY: el descriptor está abierto.
                    unsafe { libc::posix_fadvise(f.as_raw_fd(), d as i64, PETICION.min(desde + largo - d) as i64, libc::POSIX_FADV_WILLNEED) };
                }
            }
        }
    };
    std::thread::scope(|s| (0..4).for_each(|_| drop(s.spawn(uno))));
    total.into_inner().min(tope)
}

/// Bloques seguidos, juntos: (desde, largo) en bytes.
fn tramos(bloques: &BTreeSet<u64>) -> Vec<(u64, u64)> {
    let mut r: Vec<(u64, u64)> = Vec::new();
    for b in bloques.iter().map(|b| b * BLOQUE) {
        match r.last_mut() {
            Some((desde, largo)) if *desde + *largo == b => *largo += BLOQUE,
            _ => r.push((b, BLOQUE)),
        }
    }
    r
}

// ---- apuntar

/// Lo que tienen en memoria los programas del usuario que se abrieron antes de `limite`, por orden de llegada.
fn apuntar(limite: SystemTime) -> Result<Lista, Error> {
    // SAFETY: no reciben punteros.
    let (yo, pulsos, pagina) = unsafe { (libc::getuid(), libc::sysconf(libc::_SC_CLK_TCK) as u64, libc::sysconf(libc::_SC_PAGESIZE) as u64) };
    let encendido: f64 = fs::read_to_string("/proc/uptime")?.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0.0);
    let limite = encendido - SystemTime::now().duration_since(limite).unwrap_or_default().as_secs_f64();
    let mut procesos: Vec<(u64, PathBuf)> = fs::read_dir("/proc")?
        .flatten()
        .filter(|e| e.file_name().as_encoded_bytes().iter().all(u8::is_ascii_digit) && e.metadata().is_ok_and(|m| m.uid() == yo))
        .filter_map(|e| Some((empezo(&fs::read_to_string(e.path().join("stat")).ok()?)?, e.path())))
        .filter(|(t, _)| *t as f64 / pulsos as f64 <= limite)
        .collect();
    procesos.sort();

    let (mut lista, mut donde) = (Lista::new(), HashMap::<PathBuf, usize>::new());
    for (_, p) in procesos {
        // Un proceso puede terminar entre medias, y los protegidos no se dejan mirar.
        let (Ok(mapas), Ok(paginas)) = (fs::read_to_string(p.join("maps")), File::open(p.join("pagemap"))) else { continue };
        for (desde, hasta, corrido, ruta) in mapas.lines().filter_map(tramo_de) {
            let mut datos = vec![0u8; ((hasta - desde) / pagina * 8) as usize];
            if paginas.read_exact_at(&mut datos, desde / pagina * 8).is_err() {
                continue;
            }
            let i = *donde.entry(ruta.into()).or_insert_with(|| {
                lista.push((ruta.into(), BTreeSet::new()));
                lista.len() - 1
            });
            for (n, e) in datos.as_chunks::<8>().0.iter().enumerate() {
                // Bit 63: está en memoria. Bit 61: viene de un archivo.
                if u64::from_ne_bytes(*e) >> 61 & 0b101 == 0b101 {
                    lista[i].1.insert((corrido + n as u64 * pagina) / BLOQUE);
                }
            }
        }
    }
    lista.retain(|(_, b)| !b.is_empty());
    Ok(lista)
}

fn juntar(lista: &mut Lista, otra: Lista) {
    let donde: HashMap<PathBuf, usize> = lista.iter().enumerate().map(|(i, (r, _))| (r.clone(), i)).collect();
    for (ruta, bloques) in otra {
        match donde.get(&ruta) {
            Some(&i) => lista[i].1.extend(bloques),
            None => lista.push((ruta, bloques)),
        }
    }
}

/// El campo 22 de `stat`. El nombre, entre paréntesis, puede llevar espacios.
fn empezo(stat: &str) -> Option<u64> {
    stat.rsplit_once(") ")?.1.split(' ').nth(19)?.parse().ok()
}

/// Una línea de `maps`: principio, final, posición en el archivo y archivo.
fn tramo_de(linea: &str) -> Option<(u64, u64, u64, &str)> {
    let ruta = &linea[linea.find('/')?..];
    if ruta.ends_with(" (deleted)") || ruta.contains(['\t', '\\']) || FUERA.iter().any(|f| ruta.starts_with(f)) {
        return None;
    }
    let mut campos = linea.split(' ');
    let (desde, hasta) = campos.next()?.split_once('-')?;
    let hexa = |t| u64::from_str_radix(t, 16).ok();
    Some((hexa(desde)?, hexa(hasta)?, hexa(campos.nth(1)?)?, ruta))
}

// ---- la lista en el disco: archivo, tabulador y tramos de bloques («3+2» son el 3 y el 4)

fn escribir(lista: &Lista) -> String {
    let linea = |(ruta, bloques): &(PathBuf, BTreeSet<u64>)| {
        let t: Vec<_> = tramos(bloques).iter().map(|(d, l)| format!("{}+{}", d / BLOQUE, l / BLOQUE)).collect();
        format!("{}\t{}\n", ruta.display(), t.join(" "))
    };
    lista.iter().map(linea).collect()
}

fn entender(texto: &str) -> Lista {
    let tramo = |t: &str| {
        let (d, l) = t.split_once('+')?;
        let (d, l) = (d.parse::<u64>().ok()?, l.parse::<u64>().ok()?);
        (d < TOPE && l <= TOPE / BLOQUE).then(|| d..d + l)
    };
    texto
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(ruta, t)| (ruta.into(), t.split(' ').filter_map(tramo).flatten().collect()))
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_lista_va_y_vuelve() {
        let lista: Lista = vec![("/usr/lib/a b.so".into(), [0, 1, 2, 7].into()), ("/usr/bin/x".into(), [4].into())];
        assert_eq!(escribir(&lista), "/usr/lib/a b.so\t0+3 7+1\n/usr/bin/x\t4+1\n");
        assert_eq!(entender(&escribir(&lista)), lista);
        assert_eq!(entender("basura\n/x\t1+99999999999 a+b 3+1\n"), vec![("/x".into(), [3].into())]);
    }

    #[test]
    fn juntar_no_repite() {
        let mut lista: Lista = vec![("/a".into(), [1].into()), ("/b".into(), [2].into())];
        juntar(&mut lista, vec![("/b".into(), [2, 3].into()), ("/c".into(), [4].into())]);
        assert_eq!(escribir(&lista), "/a\t1+1\n/b\t2+2\n/c\t4+1\n");
    }

    #[test]
    fn mapas_y_stat() {
        let l = "7f00-9f00 r-xp 00001000 08:02 123    /usr/lib/con espacio.so";
        assert_eq!(tramo_de(l), Some((0x7f00, 0x9f00, 0x1000, "/usr/lib/con espacio.so")));
        assert_eq!(tramo_de("7f00-9f00 rw-p 00000000 00:00 0    [heap]"), None);
        assert_eq!(tramo_de("7f00-9f00 rw-s 00000000 00:01 9    /memfd:x (deleted)"), None);
        let stat = format!("12 (a) b) S {} 777 0", (4..22).map(|n| n.to_string()).collect::<Vec<_>>().join(" "));
        assert_eq!(empezo(&stat), Some(777));
    }

    #[test]
    fn se_ve_a_si_mismo() {
        let lista = apuntar(SystemTime::now() + Duration::from_secs(1)).unwrap();
        let yo = std::env::current_exe().unwrap();
        assert!(lista.iter().any(|(r, b)| *r == yo && !b.is_empty()));
        assert!(leer(&lista, 1 << 20) <= 1 << 20);
    }
}
