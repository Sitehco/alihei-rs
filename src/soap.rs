//! Cliente SOAP 1.1 contra el servicio `billService` de SUNAT
//! (`sendBill`): el mismo contrato que usa la referencia PHP via su WSDL
//! empaquetado, reconstruido aqui a mano porque Rust no tiene un cliente
//! SOAP/WSDL de proposito general equivalente a `\SoapClient` de PHP.
//!
//! Estilo document/literal, autenticacion WS-Security UsernameToken
//! (PasswordText) -- RUC+usuario SOL como username, clave SOL como
//! password.
//!
//! Transporte HTTP con `reqwest` de forma async (`.await`): quien llama
//! necesita un runtime async (p.ej. `tokio`) corriendo. Pensado para un
//! servicio que atienda muchos clientes a la vez sin bloquear un hilo
//! entero por cada envio en espera de SUNAT.

use base64::{engine::general_purpose::STANDARD, Engine};
use std::io::{Cursor, Read, Write};

pub const BETA_ENDPOINT: &str = "https://e-beta.sunat.gob.pe/ol-ti-itcpfegem-beta/billService";
pub const PRODUCTION_ENDPOINT: &str = "https://e-factura.sunat.gob.pe/ol-ti-itcpfegem/billService";

/// Guia de Remision (GRE): mismo contrato `sendBill`, otro servicio SUNAT.
/// La referencia PHP lo marca deprecated a favor de la API REST de GRE
/// 2.0, pero el endpoint SOAP sigue activo en beta y es el que esta
/// libreria reutiliza (no hay motivo para duplicar el cliente SOAP por un
/// detalle de URL).
pub const GRE_BETA_ENDPOINT: &str =
    "https://e-beta.sunat.gob.pe/ol-ti-itemision-guia-gem-beta/billService";
pub const GRE_PRODUCTION_ENDPOINT: &str =
    "https://e-guiaremision.sunat.gob.pe/ol-ti-itemision-guia-gem/billService";
const SOAP_ACTION: &str = "urn:sendBill";
const GET_STATUS_SOAP_ACTION: &str = "urn:getStatus";
const SEND_SUMMARY_SOAP_ACTION: &str = "urn:sendSummary";
const SEND_PACK_SOAP_ACTION: &str = "urn:sendPack";

#[derive(Debug)]
pub enum SoapError {
    Zip(String),
    Http(String),
    Xml(String),
    /// SUNAT devolvio un `soapenv:Fault` (p.ej. credenciales invalidas,
    /// comprobante duplicado, firma invalida).
    Fault { code: String, message: String },
}

impl std::fmt::Display for SoapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SoapError::Zip(e) => write!(f, "error comprimiendo el XML: {e}"),
            SoapError::Http(e) => write!(f, "error de red: {e}"),
            SoapError::Xml(e) => write!(f, "respuesta SOAP invalida: {e}"),
            SoapError::Fault { code, message } => write!(f, "SUNAT rechazo el envio [{code}]: {message}"),
        }
    }
}

impl std::error::Error for SoapError {}

/// Comprime `xml_content` como un unico archivo `{file_stem}.xml` dentro de
/// un .zip (en memoria), tal como espera `sendBill`.
pub fn zip_single_xml(file_stem: &str, xml_content: &str) -> Result<Vec<u8>, SoapError> {
    let mut buf = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut buf));
        let options: zip::write::FileOptions<'_, ()> =
            zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        writer
            .start_file(format!("{file_stem}.xml"), options)
            .map_err(|e| SoapError::Zip(e.to_string()))?;
        writer
            .write_all(xml_content.as_bytes())
            .map_err(|e| SoapError::Zip(e.to_string()))?;
        writer.finish().map_err(|e| SoapError::Zip(e.to_string()))?;
    }
    Ok(buf)
}

/// Comprime varios comprobantes ya firmados en un unico .zip, uno por
/// entrada (`{file_stem}.xml`), para `send_pack`.
pub fn zip_many_xml(documents: &[(String, String)]) -> Result<Vec<u8>, SoapError> {
    let mut buf = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut buf));
        let options: zip::write::FileOptions<'_, ()> =
            zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (file_stem, xml_content) in documents {
            writer
                .start_file(format!("{file_stem}.xml"), options)
                .map_err(|e| SoapError::Zip(e.to_string()))?;
            writer
                .write_all(xml_content.as_bytes())
                .map_err(|e| SoapError::Zip(e.to_string()))?;
        }
        writer.finish().map_err(|e| SoapError::Zip(e.to_string()))?;
    }
    Ok(buf)
}

/// Busca la primera entrada `.xml` del zip (SUNAT a veces incluye entradas
/// de directorio, p.ej. `dummy/`, antes del archivo real).
fn unzip_single_file(zip_bytes: &[u8]) -> Result<(String, Vec<u8>), SoapError> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(zip_bytes)).map_err(|e| SoapError::Zip(e.to_string()))?;
    let xml_index = (0..archive.len())
        .find(|&i| {
            archive
                .by_index(i)
                .map(|f| f.name().to_ascii_lowercase().ends_with(".xml"))
                .unwrap_or(false)
        })
        .ok_or_else(|| SoapError::Zip("el .zip de respuesta no contiene ningun archivo .xml".into()))?;
    let mut file = archive
        .by_index(xml_index)
        .map_err(|e| SoapError::Zip(e.to_string()))?;
    let name = file.name().to_string();
    let mut content = Vec::new();
    file.read_to_end(&mut content)
        .map_err(|e| SoapError::Zip(e.to_string()))?;
    Ok((name, content))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn build_envelope(username: &str, password: &str, file_name: &str, content_base64: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<soapenv:Envelope xmlns:soapenv="http://schemas.xmlsoap.org/soap/envelope/" xmlns:ser="http://service.sunat.gob.pe">
<soapenv:Header>
<wsse:Security xmlns:wsse="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-wssecurity-secext-1.0.xsd">
<wsse:UsernameToken>
<wsse:Username>{username}</wsse:Username>
<wsse:Password Type="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-username-token-profile-1.0#PasswordText">{password}</wsse:Password>
</wsse:UsernameToken>
</wsse:Security>
</soapenv:Header>
<soapenv:Body>
<ser:sendBill>
<fileName>{file_name}</fileName>
<contentFile>{content_base64}</contentFile>
</ser:sendBill>
</soapenv:Body>
</soapenv:Envelope>"#,
        username = escape(username),
        password = escape(password),
        file_name = escape(file_name),
        content_base64 = content_base64,
    )
}

pub struct SendBillResult {
    /// Nombre del archivo del CDR dentro del .zip de respuesta
    /// (`R-{ruc}-{tipo}-{serie}-{numero}.xml`).
    pub cdr_file_name: String,
    /// Contenido del CDR (XML UBL ApplicationResponse) ya descomprimido.
    pub cdr_xml: String,
    /// El .zip del CDR tal cual lo mando SUNAT (sin descomprimir) --
    /// guardalo intacto si necesitas conservar evidencia legal del envio.
    pub cdr_zip: Vec<u8>,
}

/// Envia un comprobante ya firmado (`signed_xml`) a `endpoint` (usar
/// [`BETA_ENDPOINT`] o [`PRODUCTION_ENDPOINT`]) y devuelve el CDR que
/// responde SUNAT. Arma el .zip internamente -- si ya tienes el .zip
/// firmado guardado (p.ej. para reenviarlo tal cual, sin reconstruirlo
/// byte a byte), usa [`send_bill_zip`] en su lugar.
///
/// `file_stem` es el nombre sin extension que exige SUNAT:
/// `{ruc}-{tipoDoc}-{serie}-{numero}` (p.ej. `20123456789-01-F001-1`).
pub async fn send_bill(
    endpoint: &str,
    username: &str,
    password: &str,
    file_stem: &str,
    signed_xml: &str,
) -> Result<SendBillResult, SoapError> {
    let zip_bytes = zip_single_xml(file_stem, signed_xml)?;
    send_bill_zip(endpoint, username, password, file_stem, &zip_bytes).await
}

/// Igual que [`send_bill`], pero recibe el .zip ya armado (p.ej. el que
/// guardaste tras firmar, para reenviarlo exactamente igual en vez de
/// reconstruirlo -- reconstruirlo podria dar un .zip binariamente
/// distinto, aunque el contenido XML sea el mismo, por metadatos de
/// compresion).
pub async fn send_bill_zip(
    endpoint: &str,
    username: &str,
    password: &str,
    file_stem: &str,
    zip_bytes: &[u8],
) -> Result<SendBillResult, SoapError> {
    let content_base64 = STANDARD.encode(zip_bytes);
    // Mayuscula, igual que el nombre con el que SUNAT espera recibir (y
    // devuelve) el .zip en la practica -- confirmado contra el servicio
    // real, no solo contra el WSDL/ejemplos.
    let file_name = format!("{file_stem}.ZIP");
    let envelope = build_envelope(username, password, &file_name, &content_base64);

    let body = post_envelope(endpoint, SOAP_ACTION, envelope).await?;

    parse_send_bill_response(&body)
}

/// Envia `envelope` por POST y devuelve el cuerpo de la respuesta como
/// texto, sin importar el status HTTP: SUNAT siempre responde un
/// `soapenv:Envelope` valido (con o sin `Fault`) incluso en 500, asi que
/// el fault se parsea del cuerpo, no del status -- solo un fallo de red
/// real (conexion rechazada, TLS, DNS) se trata como `SoapError::Http`.
async fn post_envelope(endpoint: &str, soap_action: &str, envelope: String) -> Result<String, SoapError> {
    let response = reqwest::Client::new()
        .post(endpoint)
        .header("Content-Type", "text/xml;charset=UTF-8")
        .header("SOAPAction", soap_action)
        .body(envelope)
        .send()
        .await
        .map_err(|e| SoapError::Http(e.to_string()))?;

    response
        .text()
        .await
        .map_err(|e| SoapError::Http(e.to_string()))
}

/// Envia un Resumen Diario (`crate::summary::Summary`) o una Comunicacion
/// de Baja (`crate::voided::Voided`) ya firmados: operacion `sendSummary`,
/// mismo contrato que `send_bill` salvo que la respuesta es un `ticket`
/// (no un CDR inmediato) -- el envio es asincrono, el CDR real se obtiene
/// despues con [`get_status`].
///
/// `file_stem` es `{ruc}-{xmlId}` (p.ej. `Summary::file_stem()` /
/// `Voided::file_stem()`).
pub async fn send_summary(
    endpoint: &str,
    username: &str,
    password: &str,
    file_stem: &str,
    signed_xml: &str,
) -> Result<String, SoapError> {
    let zip_bytes = zip_single_xml(file_stem, signed_xml)?;
    let content_base64 = STANDARD.encode(&zip_bytes);
    let file_name = format!("{file_stem}.zip");
    let envelope = build_send_summary_envelope(username, password, &file_name, &content_base64);

    let body = post_envelope(endpoint, SEND_SUMMARY_SOAP_ACTION, envelope).await?;

    parse_send_summary_response(&body)
}

fn build_send_summary_envelope(
    username: &str,
    password: &str,
    file_name: &str,
    content_base64: &str,
) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<soapenv:Envelope xmlns:soapenv="http://schemas.xmlsoap.org/soap/envelope/" xmlns:ser="http://service.sunat.gob.pe">
<soapenv:Header>
<wsse:Security xmlns:wsse="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-wssecurity-secext-1.0.xsd">
<wsse:UsernameToken>
<wsse:Username>{username}</wsse:Username>
<wsse:Password Type="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-username-token-profile-1.0#PasswordText">{password}</wsse:Password>
</wsse:UsernameToken>
</wsse:Security>
</soapenv:Header>
<soapenv:Body>
<ser:sendSummary>
<fileName>{file_name}</fileName>
<contentFile>{content_base64}</contentFile>
</ser:sendSummary>
</soapenv:Body>
</soapenv:Envelope>"#,
        username = escape(username),
        password = escape(password),
        file_name = escape(file_name),
        content_base64 = content_base64,
    )
}

fn parse_send_summary_response(body: &str) -> Result<String, SoapError> {
    let doc = roxmltree::Document::parse(body).map_err(|e| SoapError::Xml(e.to_string()))?;

    if let Some(fault) = fault_from_document(&doc) {
        return Err(fault);
    }

    doc.descendants()
        .find(|n| n.has_tag_name("ticket"))
        .and_then(|n| n.text())
        .map(|t| t.to_string())
        .ok_or_else(|| SoapError::Xml("no se encontro <ticket> en la respuesta".into()))
}

/// Envia varios comprobantes ya firmados en un solo .zip asincrono
/// (`sendPack`): a diferencia de `send_bill`, pensado para lotes grandes
/// (SUNAT no especifica un limite fijo de documentos por paquete en el
/// WSDL). Devuelve un `ticket`, igual que [`send_summary`] -- el CDR de
/// cada comprobante se obtiene despues con [`get_status`].
///
/// A diferencia de `send_bill`/`send_summary`, la referencia PHP que el
/// resto de esta libreria porta no implementa un cliente para esta
/// operacion -- solo la declara en el WSDL empaquetado-, asi que
/// `file_name` no sigue una convencion propia verificada: lo decide
/// quien llama, segun la guia de SUNAT para el documento que empaqueta.
pub async fn send_pack(
    endpoint: &str,
    username: &str,
    password: &str,
    file_name: &str,
    documents: &[(String, String)],
) -> Result<String, SoapError> {
    let zip_bytes = zip_many_xml(documents)?;
    let content_base64 = STANDARD.encode(&zip_bytes);
    let envelope = build_send_pack_envelope(username, password, file_name, &content_base64);

    let body = post_envelope(endpoint, SEND_PACK_SOAP_ACTION, envelope).await?;

    parse_send_summary_response(&body)
}

fn build_send_pack_envelope(
    username: &str,
    password: &str,
    file_name: &str,
    content_base64: &str,
) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<soapenv:Envelope xmlns:soapenv="http://schemas.xmlsoap.org/soap/envelope/" xmlns:ser="http://service.sunat.gob.pe">
<soapenv:Header>
<wsse:Security xmlns:wsse="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-wssecurity-secext-1.0.xsd">
<wsse:UsernameToken>
<wsse:Username>{username}</wsse:Username>
<wsse:Password Type="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-username-token-profile-1.0#PasswordText">{password}</wsse:Password>
</wsse:UsernameToken>
</wsse:Security>
</soapenv:Header>
<soapenv:Body>
<ser:sendPack>
<fileName>{file_name}</fileName>
<contentFile>{content_base64}</contentFile>
</ser:sendPack>
</soapenv:Body>
</soapenv:Envelope>"#,
        username = escape(username),
        password = escape(password),
        file_name = escape(file_name),
        content_base64 = content_base64,
    )
}

/// Si `doc` contiene un `soapenv:Fault`, lo convierte en `SoapError::Fault`.
fn fault_from_document(doc: &roxmltree::Document) -> Option<SoapError> {
    let fault = doc.descendants().find(|n| n.has_tag_name("Fault"))?;
    let code = fault
        .descendants()
        .find(|n| n.has_tag_name("faultcode"))
        .and_then(|n| n.text())
        .unwrap_or("desconocido")
        .to_string();
    let message = fault
        .descendants()
        .find(|n| n.has_tag_name("faultstring"))
        .and_then(|n| n.text())
        .unwrap_or("sin detalle")
        .to_string();
    Some(SoapError::Fault { code, message })
}

fn parse_send_bill_response(body: &str) -> Result<SendBillResult, SoapError> {
    let doc = roxmltree::Document::parse(body).map_err(|e| SoapError::Xml(e.to_string()))?;

    if let Some(fault) = fault_from_document(&doc) {
        return Err(fault);
    }

    let application_response = doc
        .descendants()
        .find(|n| n.has_tag_name("applicationResponse"))
        .and_then(|n| n.text())
        .ok_or_else(|| SoapError::Xml("no se encontro <applicationResponse> en la respuesta".into()))?;

    let cdr_zip = STANDARD
        .decode(application_response.trim())
        .map_err(|e| SoapError::Xml(format!("applicationResponse no es base64 valido: {e}")))?;
    let (cdr_file_name, cdr_bytes) = unzip_single_file(&cdr_zip)?;
    let cdr_xml =
        String::from_utf8(cdr_bytes).map_err(|e| SoapError::Xml(format!("CDR no es UTF-8 valido: {e}")))?;

    Ok(SendBillResult {
        cdr_file_name,
        cdr_xml,
        cdr_zip,
    })
}

/// Resultado de consultar un ticket (`getStatus`): el estado de un envio
/// asincrono (`sendPack`/`sendSummary`, no implementados todavia aqui, pero
/// el mismo `getStatus` sirve para consultarlos una vez que si existan).
///
/// Mismo criterio que la clase de servicio de la referencia PHP que
/// procesa esta respuesta: statusCode "98" = en proceso (sin CDR
/// todavia); "0" = aceptado (CDR en
/// `content`); "99" = procesado con observaciones/errores (tambien trae
/// CDR en `content`, con el detalle del rechazo adentro); cualquier otro
/// codigo es una excepcion del servicio (ticket invalido, etc.) que esta
/// libreria reporta igual, sin mensaje de catalogo, dejando al que llama
/// decidir que hacer con el.
pub enum TicketStatus {
    /// SUNAT todavia no termino de procesar el ticket.
    Pending,
    /// Termino de procesar, con el CDR resultante. `status_code` distingue
    /// "0" (aceptado) de "99" (procesado con observaciones/errores -- el
    /// detalle del rechazo va dentro del propio CDR); `result` trae el
    /// CDR (crudo en `cdr_zip`, y ya descomprimido en `cdr_xml`).
    Processed { status_code: String, result: SendBillResult },
    /// Codigo de estado que no es ninguno de los dos anteriores.
    Unknown(String),
}

/// Consulta el estado de un `ticket` devuelto por un envio asincrono
/// (`sendPack`/`sendSummary`). Usa el mismo `endpoint` que [`send_bill`]
/// (`billService`, no `billConsultService`: ese es un servicio distinto,
/// para consultar el CDR de un comprobante ya identificado por serie y
/// numero, no por ticket).
pub async fn get_status(
    endpoint: &str,
    username: &str,
    password: &str,
    ticket: &str,
) -> Result<TicketStatus, SoapError> {
    let envelope = build_get_status_envelope(username, password, ticket);

    let body = post_envelope(endpoint, GET_STATUS_SOAP_ACTION, envelope).await?;

    parse_get_status_response(&body)
}

fn build_get_status_envelope(username: &str, password: &str, ticket: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<soapenv:Envelope xmlns:soapenv="http://schemas.xmlsoap.org/soap/envelope/" xmlns:ser="http://service.sunat.gob.pe">
<soapenv:Header>
<wsse:Security xmlns:wsse="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-wssecurity-secext-1.0.xsd">
<wsse:UsernameToken>
<wsse:Username>{username}</wsse:Username>
<wsse:Password Type="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-username-token-profile-1.0#PasswordText">{password}</wsse:Password>
</wsse:UsernameToken>
</wsse:Security>
</soapenv:Header>
<soapenv:Body>
<ser:getStatus>
<ticket>{ticket}</ticket>
</ser:getStatus>
</soapenv:Body>
</soapenv:Envelope>"#,
        username = escape(username),
        password = escape(password),
        ticket = escape(ticket),
    )
}

fn parse_get_status_response(body: &str) -> Result<TicketStatus, SoapError> {
    let doc = roxmltree::Document::parse(body).map_err(|e| SoapError::Xml(e.to_string()))?;

    if let Some(fault) = fault_from_document(&doc) {
        return Err(fault);
    }

    let status = doc
        .descendants()
        .find(|n| n.has_tag_name("status"))
        .ok_or_else(|| SoapError::Xml("no se encontro <status> en la respuesta".into()))?;

    let status_code = status
        .descendants()
        .find(|n| n.has_tag_name("statusCode"))
        .and_then(|n| n.text())
        .ok_or_else(|| SoapError::Xml("no se encontro <statusCode> en la respuesta".into()))?;

    if status_code == "98" {
        return Ok(TicketStatus::Pending);
    }
    if status_code != "0" && status_code != "99" {
        return Ok(TicketStatus::Unknown(status_code.to_string()));
    }

    let content = status
        .descendants()
        .find(|n| n.has_tag_name("content"))
        .and_then(|n| n.text())
        .ok_or_else(|| SoapError::Xml("statusCode procesado sin <content> (CDR)".into()))?;

    let cdr_zip = STANDARD
        .decode(content.trim())
        .map_err(|e| SoapError::Xml(format!("content no es base64 valido: {e}")))?;
    let (cdr_file_name, cdr_bytes) = unzip_single_file(&cdr_zip)?;
    let cdr_xml =
        String::from_utf8(cdr_bytes).map_err(|e| SoapError::Xml(format!("CDR no es UTF-8 valido: {e}")))?;

    Ok(TicketStatus::Processed {
        status_code: status_code.to_string(),
        result: SendBillResult {
            cdr_file_name,
            cdr_xml,
            cdr_zip,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn envelope_with_status(inner: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<soap-env:Envelope xmlns:soap-env="http://schemas.xmlsoap.org/soap/envelope/">
<soap-env:Body><ns2:getStatusResponse xmlns:ns2="http://service.sunat.gob.pe">
<status>{inner}</status>
</ns2:getStatusResponse></soap-env:Body>
</soap-env:Envelope>"#
        )
    }

    #[test]
    fn pending_ticket_has_no_cdr() {
        let body = envelope_with_status("<content></content><statusCode>98</statusCode>");
        match parse_get_status_response(&body).unwrap() {
            TicketStatus::Pending => {}
            _ => panic!("se esperaba Pending"),
        }
    }

    #[test]
    fn unknown_status_code_is_reported_as_unknown() {
        let body = envelope_with_status("<statusCode>12</statusCode>");
        match parse_get_status_response(&body).unwrap() {
            TicketStatus::Unknown(code) => assert_eq!(code, "12"),
            _ => panic!("se esperaba Unknown"),
        }
    }

    #[test]
    fn accepted_ticket_unzips_the_cdr() {
        let zip = zip_single_xml("R-20000000001-09", "<ApplicationResponse>ok</ApplicationResponse>").unwrap();
        let content_b64 = STANDARD.encode(&zip);
        let body = envelope_with_status(&format!(
            "<content>{content_b64}</content><statusCode>0</statusCode>"
        ));
        match parse_get_status_response(&body).unwrap() {
            TicketStatus::Processed { status_code, result } => {
                assert_eq!(status_code, "0");
                assert_eq!(result.cdr_file_name, "R-20000000001-09.xml");
                assert!(result.cdr_xml.contains("ApplicationResponse"));
                assert_eq!(result.cdr_zip, zip);
            }
            _ => panic!("se esperaba Processed"),
        }
    }

    #[test]
    fn fault_is_reported_as_soap_error() {
        let body = r#"<?xml version="1.0" encoding="UTF-8"?>
<soap-env:Envelope xmlns:soap-env="http://schemas.xmlsoap.org/soap/envelope/">
<soap-env:Body><soap-env:Fault><faultcode>soap-env:Client</faultcode><faultstring>1033</faultstring></soap-env:Fault></soap-env:Body>
</soap-env:Envelope>"#;
        match parse_get_status_response(body) {
            Err(SoapError::Fault { code, message }) => {
                assert_eq!(code, "soap-env:Client");
                assert_eq!(message, "1033");
            }
            Err(e) => panic!("se esperaba Fault, se obtuvo otro error: {e}"),
            Ok(_) => panic!("se esperaba Fault, se obtuvo Ok"),
        }
    }
}
