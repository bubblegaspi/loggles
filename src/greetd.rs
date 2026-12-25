//! El protocolo de greetd: mensajes JSON precedidos por su largo (ver `man greetd-ipc`).

use lockles::idioma::t;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::Mutex;
use zeroize::Zeroizing;

const MAXIMO: usize = 1 << 20;

/// Una sola conexión para todos los intentos.
#[derive(Default)]
pub struct Greetd(Mutex<Option<UnixStream>>);

enum Respuesta {
    Bien,
    Pregunta { secreta: bool, informa: bool, texto: String },
    Error { de_clave: bool, texto: String },
}

impl Greetd {
    /// Comprueba la contraseña y deja la sesión pedida: greetd la empieza cuando esta pantalla termina.
    pub fn entrar(&self, usuario: &str, clave: Zeroizing<String>, orden: &[String], entorno: &[String]) -> Result<(), String> {
        let mut guardada = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut enchufe = match guardada.take() {
            Some(e) => e,
            None => {
                let ruta = std::env::var_os("GREETD_SOCK").ok_or(t("Falta greetd", "greetd is missing"))?;
                let mut nuevo = UnixStream::connect(ruta).map_err(|e| avisa(sin_respuesta(), e))?;
                // Por si la pantalla anterior se cayó a medio camino.
                let _ = pedir(&mut nuevo, &json!({"type": "cancel_session"}));
                nuevo
            }
        };
        let r = conversar(&mut enchufe, usuario, clave).and_then(|()| {
            match pedir(&mut enchufe, &json!({"type": "start_session", "cmd": orden, "env": entorno}))? {
                Respuesta::Bien => Ok(()),
                Respuesta::Error { texto, .. } => Err(avisa(t("No se pudo empezar la sesión", "Could not start the session"), texto)),
                Respuesta::Pregunta { .. } => Err(inesperado()),
            }
        });
        // Tras un fallo greetd deja la sesión a medias; si ni siquiera contesta, se conecta de nuevo la próxima vez.
        if r.is_ok() || pedir(&mut enchufe, &json!({"type": "cancel_session"})).is_ok() {
            *guardada = Some(enchufe);
        }
        r
    }
}

fn conversar(enchufe: &mut UnixStream, usuario: &str, clave: Zeroizing<String>) -> Result<(), String> {
    let mut clave = Some(clave);
    // PAM puede decirlo en varios mensajes: que la cuenta está bloqueada, y por cuánto.
    let mut avisos: Vec<String> = Vec::new();
    let mut respuesta = pedir(enchufe, &json!({"type": "create_session", "username": usuario}))?;
    // PAM puede preguntar varias cosas; aquí solo hay una contraseña que dar.
    for _ in 0..16 {
        respuesta = match respuesta {
            Respuesta::Bien => return Ok(()),
            Respuesta::Error { de_clave: true, .. } if avisos.is_empty() => return Err(t("Contraseña incorrecta", "Wrong password").into()),
            Respuesta::Error { de_clave: true, .. } => return Err(avisos.join(" ")),
            Respuesta::Error { texto, .. } => return Err(avisa(t("No se pudo comprobar", "Could not check it"), texto)),
            Respuesta::Pregunta { informa: true, texto, .. } => {
                if !texto.trim().is_empty() {
                    avisos.push(texto.trim().to_owned());
                }
                pedir(enchufe, &json!({"type": "post_auth_message_response"}))?
            }
            Respuesta::Pregunta { secreta, texto, .. } => {
                let Some(clave) = clave.take().filter(|_| secreta) else {
                    return Err(format!("{}: {}", t("Se pide algo más", "Something else is required"), texto.trim().trim_end_matches(':')));
                };
                responder(enchufe, &clave)?
            }
        };
    }
    Err(t("greetd no termina de preguntar", "greetd keeps asking").into())
}

/// A mano y no con `json!`, que dejaría copias de la contraseña en memoria.
fn responder(enchufe: &mut UnixStream, clave: &str) -> Result<Respuesta, String> {
    let mut cuerpo = Zeroizing::new(Vec::with_capacity(clave.len() * 6 + 80));
    cuerpo.extend_from_slice(br#"{"type":"post_auth_message_response","response":"#);
    serde_json::to_writer(&mut *cuerpo, clave).map_err(|e| e.to_string())?;
    cuerpo.push(b'}');
    mandar(enchufe, &cuerpo)?;
    recibir(enchufe)
}

fn pedir(enchufe: &mut UnixStream, que: &Value) -> Result<Respuesta, String> {
    mandar(enchufe, que.to_string().as_bytes())?;
    recibir(enchufe)
}

fn mandar(enchufe: &mut UnixStream, cuerpo: &[u8]) -> Result<(), String> {
    let largo = (cuerpo.len() as u32).to_ne_bytes();
    enchufe.write_all(&largo).and_then(|()| enchufe.write_all(cuerpo)).map_err(|e| avisa(sin_respuesta(), e))
}

fn recibir(enchufe: &mut UnixStream) -> Result<Respuesta, String> {
    let mut largo = [0; 4];
    enchufe.read_exact(&mut largo).map_err(|e| avisa(sin_respuesta(), e))?;
    let largo = u32::from_ne_bytes(largo) as usize;
    if largo > MAXIMO {
        return Err(inesperado());
    }
    let mut cuerpo = vec![0; largo];
    enchufe.read_exact(&mut cuerpo).map_err(|e| avisa(sin_respuesta(), e))?;
    entender(&cuerpo).ok_or_else(inesperado)
}

fn entender(cuerpo: &[u8]) -> Option<Respuesta> {
    let v: Value = serde_json::from_slice(cuerpo).ok()?;
    let texto = |n: &str| v[n].as_str().unwrap_or_default().to_owned();
    Some(match v["type"].as_str()? {
        "success" => Respuesta::Bien,
        "error" => Respuesta::Error { de_clave: v["error_type"] == "auth_error", texto: texto("description") },
        "auth_message" => {
            let tipo = v["auth_message_type"].as_str()?;
            Respuesta::Pregunta { secreta: tipo == "secret", informa: matches!(tipo, "info" | "error"), texto: texto("auth_message") }
        }
        _ => return None,
    })
}

fn sin_respuesta() -> &'static str {
    t("greetd no responde", "greetd does not answer")
}

fn inesperado() -> String {
    t("greetd respondió algo inesperado", "greetd gave an unexpected answer").into()
}

/// El detalle va al registro; en la pantalla, solo lo que se entiende.
fn avisa(que: &str, detalle: impl std::fmt::Display) -> String {
    eprintln!("loggles: {que}: {detalle}");
    que.to_owned()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn respuestas() {
        assert!(matches!(entender(br#"{"type":"success"}"#), Some(Respuesta::Bien)));
        assert!(matches!(entender(br#"{"type":"error","error_type":"auth_error","description":"x"}"#), Some(Respuesta::Error { de_clave: true, .. })));
        let p = entender(br#"{"type":"auth_message","auth_message_type":"secret","auth_message":"Password: "}"#);
        assert!(matches!(p, Some(Respuesta::Pregunta { secreta: true, informa: false, .. })));
        assert!(entender(b"{}").is_none() && entender(b"no").is_none());
    }

    /// La lanza el greetd de verdad como si fuera la pantalla (ver `pruebas/greetd.sh`).
    #[test]
    #[ignore]
    fn con_greetd_de_verdad() {
        let g = Greetd::default();
        let entra = |clave: &str| {
            let orden = [std::env::var("LOGGLES_PROGRAMA").unwrap(), "--session".into(), "/tmp/sesion".into()];
            g.entrar("persona", Zeroizing::new(clave.into()), &orden, &["XDG_SESSION_DESKTOP=prueba".into()])
        };
        assert_eq!(entra("mal").unwrap_err(), t("Contraseña incorrecta", "Wrong password"));
        assert_eq!(entra("mal \"otra\" ñ\\").unwrap_err(), t("Contraseña incorrecta", "Wrong password"));
        assert_eq!(entra("la \"buena\" ñ\\"), Ok(()));
    }
}
