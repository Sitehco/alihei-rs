//! Cliente de la API REST de GRE 2.0 (OAuth2 + JSON), el canal que SUNAT
//! exige hoy para enviar una Guia de Remision (`crate::despatch`) -- el
//! webservice SOAP (`crate::soap`) esta retirado para este tipo de
//! documento (ver `src/despatch.rs`).
//!
//! No hay una libreria PHP de referencia equivalente a `crate::soap` para
//! este contrato (si hay una: un paquete PHP generado por OpenAPI
//! Generator a partir del OpenAPI oficial de SUNAT). Esta implementacion
//! replica ese cliente -no lo reinventa-:
//!
//! - Su clase de autenticacion (`getTokenRequest()`) -- endpoint, metodo
//!   y form params del token OAuth2.
//! - Su clase de configuracion -- hosts base (autenticacion vs. CPE).
//! - Su clase de envio (`enviarCpeRequest()` / `consultarEnvioRequest()`)
//!   -- rutas, headers y forma del body/respuesta JSON.
//! - Sus modelos de documento/respuesta -- nombres de campo JSON exactos
//!   (`attributeMap`).
//! - Su test de ejemplo de uso real (incluye las credenciales publicas
//!   MODDATOS/moddatos y el formato del nombre de archivo), que confirma
//!   `hashZip` = SHA-256 en hexadecimal del .zip (`hash('sha256', $greZip)`
//!   en PHP, sin `base64`) y el flujo completo token -> enviarCpe ->
//!   consultarEnvio.
//!
//! Transporte HTTP con `reqwest` de forma async (`.await`), igual que
//! `crate::soap`: quien llama necesita un runtime async (p.ej. `tokio`)
//! corriendo.
//!
//! Tolerancia con las respuestas de SUNAT, igual que el cliente PHP:
//! - Tiempo limite de 30 s por peticion por defecto
//!   ([`DEFAULT_TIMEOUT`]/[`GreRestConfig::timeout`]), el mismo que trae
//!   Guzzle en la referencia PHP.
//! - Un status HTTP fuera de 2xx siempre se reporta como
//!   `GreRestError::Api` con su codigo, incluso si el cuerpo no es JSON
//!   valido o viene vacio -- nunca se pierde detras de un
//!   `GreRestError::Json`.
//! - `token_type` no es obligatorio en la respuesta del token; basta con
//!   `access_token`.
//! - `numTicket`/`codRespuesta`/`numError`/`indCdrGenerado` se aceptan
//!   como texto o como numero (`"1"` o `1`).
//! - `indCdrGenerado` en 1 sin `arcCdr` no es un error: `Cdr` queda en
//!   `None` y la app decide que hacer.

use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};

/// Host para obtener el token OAuth2.
pub const AUTH_HOST: &str = "https://api-seguridad.sunat.gob.pe/v1";
/// Host para enviar comprobantes y consultar su estado.
///
/// La referencia PHP que esta implementacion replica usa por defecto
/// `https://api.sunat.gob.pe/v1` (ver su clase de configuracion), sin el
/// prefijo `cpe-`. Se deja aqui `api-cpe.sunat.gob.pe` porque es el host
/// documentado por SUNAT y el que se ha probado en vivo contra el
/// servicio real; si algun dia hiciera falta el otro host, basta con pasar
/// `GreRestConfig { cpe_host: "https://api.sunat.gob.pe/v1".into(), .. }`.
pub const CPE_HOST: &str = "https://api-cpe.sunat.gob.pe/v1";
/// `scope` que exige el token para poder llamar a `CPE_HOST`.
pub const SCOPE: &str = "https://api-cpe.sunat.gob.pe";
/// Tiempo limite por peticion que usa la referencia PHP (30 s via
/// Guzzle).
pub const DEFAULT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Hosts (y tiempo limite) configurables en tiempo de ejecucion (p.ej.
/// para apuntar a un servidor falso en pruebas, sin tocar el codigo de
/// produccion). `GreRestConfig::default()` usa los hosts reales de SUNAT
/// (`AUTH_HOST`/`CPE_HOST`/`SCOPE`) y el mismo limite de 30 s que PHP.
pub struct GreRestConfig {
    pub auth_host: String,
    pub cpe_host: String,
    pub scope: String,
    pub timeout: std::time::Duration,
}

impl Default for GreRestConfig {
    fn default() -> Self {
        Self {
            auth_host: AUTH_HOST.to_string(),
            cpe_host: CPE_HOST.to_string(),
            scope: SCOPE.to_string(),
            timeout: DEFAULT_TIMEOUT,
        }
    }
}

/// Cliente HTTP con el tiempo limite de `config` ya aplicado.
fn http_client(config: &GreRestConfig) -> Result<reqwest::Client, GreRestError> {
    reqwest::Client::builder()
        .timeout(config.timeout)
        .build()
        .map_err(|e| GreRestError::Http(e.to_string()))
}

#[derive(Debug)]
pub enum GreRestError {
    Http(String),
    Json(String),
    Zip(String),
    /// SUNAT devolvio un error HTTP con cuerpo JSON (`CpeError`/
    /// `CpeErrorValidation`: `{"cod": ..., "msg": ...}`).
    Api { status: u16, cod: String, msg: String },
}

impl std::fmt::Display for GreRestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GreRestError::Http(e) => write!(f, "error de red: {e}"),
            GreRestError::Json(e) => write!(f, "respuesta JSON invalida: {e}"),
            GreRestError::Zip(e) => write!(f, "error de zip: {e}"),
            GreRestError::Api { status, cod, msg } => {
                write!(f, "SUNAT rechazo la solicitud [{status}] {cod}: {msg}")
            }
        }
    }
}

impl std::error::Error for GreRestError {}

pub struct Token {
    pub access_token: String,
    pub token_type: String,
    pub expires_in: i64,
}

/// Credenciales del API SUNAT (menu SOL "Credenciales de API SUNAT") mas
/// las credenciales SOL de siempre -- ambas son necesarias, son cosas
/// distintas.
pub struct Credentials<'a> {
    pub client_id: &'a str,
    pub client_secret: &'a str,
    /// `{RUC}{usuario SOL}`.
    pub username: &'a str,
    pub password: &'a str,
}

/// `AuthApi::getToken()`: `POST {AUTH_HOST}/clientessol/{client_id}/oauth2/token/`,
/// `application/x-www-form-urlencoded`, `grant_type=password`.
///
/// `config` es `None` para usar los hosts reales de SUNAT
/// ([`GreRestConfig::default`]); pasa `Some(&config)` solo para apuntar a
/// un servidor falso en pruebas.
pub async fn get_token(
    credentials: &Credentials<'_>,
    config: Option<&GreRestConfig>,
) -> Result<Token, GreRestError> {
    let default_config;
    let config = match config {
        Some(c) => c,
        None => {
            default_config = GreRestConfig::default();
            &default_config
        }
    };
    let auth_host = &config.auth_host;
    let url = format!(
        "{auth_host}/clientessol/{}/oauth2/token/",
        urlencode(credentials.client_id)
    );
    let body = form_urlencoded(&[
        ("grant_type", "password"),
        ("scope", config.scope.as_str()),
        ("client_id", credentials.client_id),
        ("client_secret", credentials.client_secret),
        ("username", credentials.username),
        ("password", credentials.password),
    ]);

    let response = http_client(config)?
        .post(&url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await;

    let (status, text) = read_response(response).await?;
    if status < 200 || status > 299 {
        // El cuerpo de error no siempre es JSON valido (y puede venir
        // vacio) -- lo que SUNAT SIEMPRE manda es el status HTTP, asi que
        // este nunca debe perderse detras de un GreRestError::Json.
        let value = parse_json(&text).unwrap_or(Value::Null);
        // El endpoint de token usa el formato de error OAuth2 estandar
        // (`error`/`error_description`), distinto del `CpeError`
        // (`cod`/`msg`) que usan los endpoints de `CPE_HOST` -- confirmado
        // en vivo contra el endpoint real.
        let cod = value["error"].as_str().unwrap_or("").to_string();
        let msg = value["error_description"].as_str().unwrap_or(&text).to_string();
        return Err(GreRestError::Api { status, cod, msg });
    }
    let value = parse_json(&text)?;

    Ok(Token {
        access_token: value_str(&value, "access_token")?,
        // El cliente PHP (`TokenResponseAuth::jsonSerialize`) no exige
        // `token_type`; basta con `access_token`. Si no viene, queda vacio
        // en vez de hacer fallar la llamada entera.
        token_type: to_string_flex(&value["token_type"]).unwrap_or_default(),
        expires_in: value["expires_in"].as_i64().unwrap_or(0),
    })
}

pub struct SendResult {
    pub num_ticket: String,
}

/// `CpeApi::enviarCpe()`: `POST {CPE_HOST}/contribuyente/gem/comprobantes/{filename}`,
/// `Authorization: Bearer`, cuerpo `{"archivo":{"nomArchivo","arcGreZip","hashZip"}}`.
///
/// `file_stem` es `{ruc}-09-{serie}-{numero}` (sin extension, igual que
/// `crate::despatch::Despatch` -- el path param del endpoint no lleva
/// `.ZIP`, pero `nomArchivo` dentro del body si). Arma el .zip
/// internamente -- si ya tienes el .zip firmado guardado (p.ej. para
/// reenviarlo tal cual, sin reconstruirlo byte a byte), usa [`send_zip`]
/// en su lugar.
///
/// `config` es `None` para usar los hosts reales de SUNAT
/// ([`GreRestConfig::default`]); pasa `Some(&config)` solo para apuntar a
/// un servidor falso en pruebas.
pub async fn send(
    token: &Token,
    file_stem: &str,
    signed_xml: &str,
    config: Option<&GreRestConfig>,
) -> Result<SendResult, GreRestError> {
    let zip_bytes = zip_single_xml(file_stem, signed_xml)?;
    send_zip(token, file_stem, &zip_bytes, config).await
}

/// Igual que [`send`], pero recibe el .zip ya armado (p.ej. el que
/// guardaste tras firmar, para reenviarlo exactamente igual en vez de
/// reconstruirlo -- reconstruirlo podria dar un .zip binariamente
/// distinto, aunque el contenido XML sea el mismo, por metadatos de
/// compresion).
pub async fn send_zip(
    token: &Token,
    file_stem: &str,
    zip_bytes: &[u8],
    config: Option<&GreRestConfig>,
) -> Result<SendResult, GreRestError> {
    let default_config;
    let config = match config {
        Some(c) => c,
        None => {
            default_config = GreRestConfig::default();
            &default_config
        }
    };

    let hash_hex = hex::encode(Sha256::digest(zip_bytes));
    let body = json!({
        "archivo": {
            // Mayuscula, igual que el nombre con el que SUNAT espera
            // recibir el .zip en la practica -- confirmado contra el
            // servicio real, no solo contra `CpeApiTest.php`.
            "nomArchivo": format!("{file_stem}.ZIP"),
            "arcGreZip": STANDARD.encode(zip_bytes),
            "hashZip": hash_hex,
        }
    });

    let cpe_host = &config.cpe_host;
    let url = format!("{cpe_host}/contribuyente/gem/comprobantes/{}", urlencode(file_stem));
    let response = http_client(config)?
        .post(&url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {}", token.access_token))
        .body(body.to_string())
        .send()
        .await;

    let (status, text) = read_response(response).await?;
    if status < 200 || status > 299 {
        let value = parse_json(&text).unwrap_or(Value::Null);
        return Err(api_error(status, &value, &text));
    }
    let value = parse_json(&text)?;

    Ok(SendResult {
        num_ticket: value_str_flex(&value, "numTicket")?,
    })
}

/// CDR tal como lo devuelve `consultarEnvio` (`StatusResponse::arcCdr`,
/// ya decodificado de base64 y descomprimido).
pub struct Cdr {
    /// El .zip del CDR tal cual lo mando SUNAT -- guardalo intacto si
    /// necesitas conservar evidencia legal del envio (igual criterio que
    /// `storage/app/private/electronic-documents` en `apis.admin`).
    pub zip: Vec<u8>,
    /// Contenido del CDR (XML UBL `ApplicationResponse`) ya
    /// descomprimido.
    pub xml: String,
}

/// Error reportado junto al estado del envio (`StatusResponseError`:
/// `numError`/`desError`). OJO: puede venir incluso cuando `cod_respuesta`
/// no es "99" -- el propio test de ejemplo de la referencia PHP tiene un
/// `switch` sin `break` entre los casos "99"
/// y "0": un envio "99" (procesado con error) puede ADEMAS traer un CDR
/// generado, y en teoria un "0" tambien podria traer `error` (el PHP
/// vendorizado no lo descarta). Por eso `error` y `cdr` en
/// `EnvioStatus::Done` son independientes entre si, no mutuamente
/// excluyentes.
pub struct EnvioError {
    pub code: String,
    pub message: String,
}

/// Estado de un envio consultado via `consultarEnvio` (catalogo de
/// `codRespuesta`: "98" en proceso, "0" aceptado, "99" procesado con
/// error).
pub enum EnvioStatus {
    Pending,
    /// Terminado de procesar ("0" o "99"): `cdr`/`error` son
    /// independientes, pueden venir ambos, uno solo, o ninguno (ver
    /// docblock de `EnvioError`).
    Done {
        cod_respuesta: String,
        cdr: Option<Cdr>,
        error: Option<EnvioError>,
    },
    /// Codigo de estado que no es ninguno de los anteriores.
    Unknown(String),
}

/// `CpeApi::consultarEnvio()`: `GET {CPE_HOST}/contribuyente/gem/comprobantes/envios/{numTicket}`.
///
/// `config` es `None` para usar los hosts reales de SUNAT
/// ([`GreRestConfig::default`]); pasa `Some(&config)` solo para apuntar a
/// un servidor falso en pruebas.
pub async fn consultar_envio(
    token: &Token,
    num_ticket: &str,
    config: Option<&GreRestConfig>,
) -> Result<EnvioStatus, GreRestError> {
    let default_config;
    let config = match config {
        Some(c) => c,
        None => {
            default_config = GreRestConfig::default();
            &default_config
        }
    };
    let cpe_host = &config.cpe_host;
    let url = format!(
        "{cpe_host}/contribuyente/gem/comprobantes/envios/{}",
        urlencode(num_ticket)
    );
    let response = http_client(config)?
        .get(&url)
        .header("Authorization", format!("Bearer {}", token.access_token))
        .send()
        .await;

    let (status, text) = read_response(response).await?;
    if status < 200 || status > 299 {
        let value = parse_json(&text).unwrap_or(Value::Null);
        return Err(api_error(status, &value, &text));
    }
    let value = parse_json(&text)?;

    let cod_respuesta = value_str_flex(&value, "codRespuesta")?;
    if cod_respuesta == "98" {
        return Ok(EnvioStatus::Pending);
    }
    if cod_respuesta != "0" && cod_respuesta != "99" {
        return Ok(EnvioStatus::Unknown(cod_respuesta));
    }

    let error = value.get("error").filter(|e| e.is_object()).map(|error| EnvioError {
        code: to_string_flex(&error["numError"]).unwrap_or_default(),
        message: error["desError"].as_str().unwrap_or("").to_string(),
    });

    let cdr_generado = match value.get("indCdrGenerado") {
        Some(v) => match v.as_str() {
            Some(s) => s == "1" || s.eq_ignore_ascii_case("true"),
            None => v.as_i64() == Some(1) || v.as_bool() == Some(true),
        },
        None => false,
    };

    // `indCdrGenerado` en 1/"1" sin `arcCdr` no es un error de formato --
    // la app decide que hacer con un envio sin CDR, en vez de que esta
    // funcion falle por un campo que SUNAT, en la practica, a veces omite.
    let cdr = match cdr_generado.then(|| value.get("arcCdr")).flatten().and_then(to_string_flex) {
        Some(arc_cdr) => {
            let cdr_zip = STANDARD
                .decode(arc_cdr.trim())
                .map_err(|e| GreRestError::Zip(format!("arcCdr no es base64 valido: {e}")))?;
            let (_, cdr_bytes) = unzip_single_file(&cdr_zip)?;
            let cdr_xml = String::from_utf8(cdr_bytes)
                .map_err(|e| GreRestError::Zip(format!("CDR no es UTF-8 valido: {e}")))?;
            Some(Cdr { zip: cdr_zip, xml: cdr_xml })
        }
        None => None,
    };

    Ok(EnvioStatus::Done { cod_respuesta, cdr, error })
}

fn zip_single_xml(file_stem: &str, xml_content: &str) -> Result<Vec<u8>, GreRestError> {
    let mut buf = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut buf));
        let options: zip::write::FileOptions<'_, ()> =
            zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        writer
            .start_file(format!("{file_stem}.XML"), options)
            .map_err(|e| GreRestError::Zip(e.to_string()))?;
        std::io::Write::write_all(&mut writer, xml_content.as_bytes())
            .map_err(|e| GreRestError::Zip(e.to_string()))?;
        writer.finish().map_err(|e| GreRestError::Zip(e.to_string()))?;
    }
    Ok(buf)
}

fn unzip_single_file(zip_bytes: &[u8]) -> Result<(String, Vec<u8>), GreRestError> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(zip_bytes)).map_err(|e| GreRestError::Zip(e.to_string()))?;
    let xml_index = (0..archive.len())
        .find(|&i| {
            archive
                .by_index(i)
                .map(|f| f.name().to_ascii_lowercase().ends_with(".xml"))
                .unwrap_or(false)
        })
        .ok_or_else(|| GreRestError::Zip("el .zip de respuesta no contiene ningun archivo .xml".into()))?;
    let mut file = archive.by_index(xml_index).map_err(|e| GreRestError::Zip(e.to_string()))?;
    let name = file.name().to_string();
    let mut content = Vec::new();
    file.read_to_end(&mut content).map_err(|e| GreRestError::Zip(e.to_string()))?;
    Ok((name, content))
}

/// SUNAT siempre responde un cuerpo JSON legible incluso en 4xx/5xx (el
/// error real viene en `cod`/`msg`, ver `api_error`), asi que un status
/// HTTP de error no se trata aqui como fallo de red -- solo una falla de
/// conexion real (DNS, TLS, timeout) se convierte en `GreRestError::Http`.
async fn read_response(response: reqwest::Result<reqwest::Response>) -> Result<(u16, String), GreRestError> {
    let resp = response.map_err(|e| GreRestError::Http(e.to_string()))?;
    let status = resp.status().as_u16();
    let text = resp.text().await.map_err(|e| GreRestError::Http(e.to_string()))?;
    Ok((status, text))
}

fn parse_json(text: &str) -> Result<Value, GreRestError> {
    serde_json::from_str(text).map_err(|e| GreRestError::Json(format!("{e}: {text}")))
}

fn value_str(value: &Value, key: &str) -> Result<String, GreRestError> {
    value[key]
        .as_str()
        .map(|s| s.to_string())
        .ok_or_else(|| GreRestError::Json(format!("falta el campo \"{key}\" en la respuesta")))
}

/// SUNAT no es consistente con el tipo de varios campos (`numTicket`,
/// `codRespuesta`, `numError`, `indCdrGenerado`): a veces los manda como
/// texto (`"1"`) y a veces como numero (`1`). Acepta ambos.
fn to_string_flex(value: &Value) -> Option<String> {
    if let Some(s) = value.as_str() {
        return Some(s.to_string());
    }
    if let Some(n) = value.as_i64() {
        return Some(n.to_string());
    }
    if let Some(f) = value.as_f64() {
        return Some(f.to_string());
    }
    value.as_bool().map(|b| b.to_string())
}

fn value_str_flex(value: &Value, key: &str) -> Result<String, GreRestError> {
    to_string_flex(&value[key])
        .ok_or_else(|| GreRestError::Json(format!("falta el campo \"{key}\" en la respuesta")))
}

/// `CpeError`/`CpeErrorValidation`: `{"cod": ..., "msg": ...}`.
fn api_error(status: u16, value: &Value, raw: &str) -> GreRestError {
    let cod = value["cod"].as_str().unwrap_or("").to_string();
    let msg = value["msg"].as_str().unwrap_or(raw).to_string();
    GreRestError::Api { status, cod, msg }
}

fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn form_urlencoded(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", urlencode(k), urlencode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Hex encoding minimo (evita depender de la crate `hex` solo para esto).
mod hex {
    pub fn encode(bytes: impl AsRef<[u8]>) -> String {
        bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_single_xml_and_hash_are_deterministic() {
        let zip1 = zip_single_xml("20000000001-09-T001-1", "<DespatchAdvice/>").unwrap();
        let zip2 = zip_single_xml("20000000001-09-T001-1", "<DespatchAdvice/>").unwrap();
        assert_eq!(zip1, zip2);
        let (name, content) = unzip_single_file(&zip1).unwrap();
        assert_eq!(name, "20000000001-09-T001-1.XML");
        assert_eq!(content, b"<DespatchAdvice/>");
    }

    #[test]
    fn parses_a_token_response() {
        let value = parse_json(r#"{"access_token":"abc","token_type":"bearer","expires_in":3600}"#).unwrap();
        assert_eq!(value_str(&value, "access_token").unwrap(), "abc");
        assert_eq!(value["expires_in"].as_i64().unwrap(), 3600);
    }

    #[test]
    fn parses_a_pending_status_response() {
        let value = parse_json(r#"{"codRespuesta":"98"}"#).unwrap();
        assert_eq!(value_str(&value, "codRespuesta").unwrap(), "98");
    }

    #[test]
    fn done_status_keeps_cdr_zip_and_error_independent_of_each_other() {
        // Caso real segun CpeApiTest.php: codRespuesta "99" (procesado
        // con error) puede traer un CDR generado al mismo tiempo (el
        // switch de PHP no corta antes de revisar indCdrGenerado).
        let zip = zip_single_xml("20000000001-09-T001-1", "<ApplicationResponse/>").unwrap();
        let value = parse_json(&format!(
            r#"{{"codRespuesta":"99","indCdrGenerado":"1","arcCdr":"{}","error":{{"numError":"4001","desError":"Observado"}}}}"#,
            STANDARD.encode(&zip)
        ))
        .unwrap();

        let cod_respuesta = value_str(&value, "codRespuesta").unwrap();
        assert_eq!(cod_respuesta, "99");

        let error = value.get("error").filter(|e| e.is_object()).map(|error| EnvioError {
            code: error["numError"].as_str().unwrap_or("").to_string(),
            message: error["desError"].as_str().unwrap_or("").to_string(),
        });
        assert_eq!(error.as_ref().unwrap().code, "4001");
        assert_eq!(error.as_ref().unwrap().message, "Observado");

        let cdr_generado = value["indCdrGenerado"].as_str().map(|s| s == "1").unwrap_or(false);
        assert!(cdr_generado);
        let arc_cdr = value_str(&value, "arcCdr").unwrap();
        let cdr_zip = STANDARD.decode(arc_cdr.trim()).unwrap();
        let (_, cdr_bytes) = unzip_single_file(&cdr_zip).unwrap();
        assert_eq!(cdr_bytes, b"<ApplicationResponse/>");
    }

    #[test]
    fn parses_an_api_error_body() {
        let value = parse_json(r#"{"cod":"0160","msg":"El contribuyente no tiene permiso"}"#).unwrap();
        let err = api_error(401, &value, "");
        match err {
            GreRestError::Api { status, cod, msg } => {
                assert_eq!(status, 401);
                assert_eq!(cod, "0160");
                assert_eq!(msg, "El contribuyente no tiene permiso");
            }
            _ => panic!("se esperaba Api"),
        }
    }

    #[test]
    fn urlencodes_special_characters() {
        assert_eq!(urlencode("20000000001-09-T001-1"), "20000000001-09-T001-1");
        assert_eq!(urlencode("a b"), "a%20b");
    }

    #[test]
    fn value_str_flex_accepts_text_or_number() {
        let value = parse_json(r#"{"numTicket":"123","codRespuesta":99,"numError":4001}"#).unwrap();
        assert_eq!(value_str_flex(&value, "numTicket").unwrap(), "123");
        assert_eq!(value_str_flex(&value, "codRespuesta").unwrap(), "99");
        assert_eq!(value_str_flex(&value, "numError").unwrap(), "4001");
    }

    #[test]
    fn token_type_is_optional() {
        // El cliente PHP no exige `token_type`; basta con `access_token`.
        let value = parse_json(r#"{"access_token":"abc","expires_in":3600}"#).unwrap();
        assert_eq!(value_str(&value, "access_token").unwrap(), "abc");
        assert_eq!(to_string_flex(&value["token_type"]), None);
    }

    #[test]
    fn cdr_generado_as_number_without_arc_cdr_is_not_an_error() {
        // indCdrGenerado puede llegar como numero (1, no "1"), y SUNAT
        // puede omitir arcCdr aunque indique que si se genero el CDR: eso
        // no debe hacer fallar la consulta, solo dejar `cdr` en None.
        let value = parse_json(r#"{"codRespuesta":"99","indCdrGenerado":1}"#).unwrap();

        let cdr_generado = match value.get("indCdrGenerado") {
            Some(v) => match v.as_str() {
                Some(s) => s == "1" || s.eq_ignore_ascii_case("true"),
                None => v.as_i64() == Some(1) || v.as_bool() == Some(true),
            },
            None => false,
        };
        assert!(cdr_generado);

        let arc_cdr = cdr_generado.then(|| value.get("arcCdr")).flatten().and_then(to_string_flex);
        assert_eq!(arc_cdr, None);
    }

    #[test]
    fn api_error_falls_back_to_raw_body_when_it_is_not_json() {
        // Un 4xx/5xx sin cuerpo JSON valido (o vacio) no debe convertirse
        // en GreRestError::Json: el status HTTP nunca debe perderse.
        let value = parse_json("no es json").unwrap_or(Value::Null);
        let err = api_error(500, &value, "no es json");
        match err {
            GreRestError::Api { status, cod, msg } => {
                assert_eq!(status, 500);
                assert_eq!(cod, "");
                assert_eq!(msg, "no es json");
            }
            _ => panic!("se esperaba Api"),
        }
    }
}
