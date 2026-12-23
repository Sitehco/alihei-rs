//! Prueba manual, en vivo, contra el ambiente BETA real de SUNAT: empaqueta
//! dos Boletas firmadas en un solo `sendPack` y consulta el ticket con
//! `getStatus`.
//!
//! A diferencia de `send_bill`/`send_summary`, la referencia PHP no
//! implementa un cliente para `sendPack` (solo lo declara en el WSDL): esta prueba sirve
//! sobre todo para confirmar que el envoltorio SOAP (operacion, contrato
//! fileName/contentFile, respuesta ticket) descrito en el WSDL es correcto
//! contra el servicio real, incluso si SUNAT termina rechazando el
//! contenido por una regla de negocio no documentada aqui.
//!
//! `cargo run --example send_pack_to_sunat_beta`

use alihei_rs::soap::{self, TicketStatus};
use alihei_rs::ubl::{Address, Customer, Invoice, InvoiceLine, Issuer};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::sleep;

fn load_cert_and_key() -> (String, String) {
    let cert_pem = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/cert.pem"
    ))
    .unwrap();
    let key_pem = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/key.pem"
    ))
    .unwrap();
    let cert_der_base64: String = cert_pem.lines().filter(|l| !l.starts_with("-----")).collect();
    (cert_der_base64, key_pem)
}

fn boleta(ruc: &str, numero: &str, cert_der_base64: &str, key_pem: &str) -> (String, String) {
    let invoice = Invoice {
        document_type_code: "03".to_string(),
        serie: "B001".to_string(),
        numero: numero.to_string(),
        issue_date: "2026-12-20".to_string(),
        issue_time: "10:00:00".to_string(),
        currency_code: "PEN".to_string(),
        operation_type_code: "0101".to_string(),
        issuer: Issuer {
            ruc: ruc.to_string(),
            razon_social: "EMPRESA DE PRUEBA ALIHEI-RS".to_string(),
            address: Address {
                ubigeo: "150101".to_string(),
                cod_local: "0000".to_string(),
                provincia: "LIMA".to_string(),
                departamento: "LIMA".to_string(),
                distrito: "LIMA".to_string(),
                direccion: "AV. SIEMPRE VIVA 123".to_string(),
                codigo_pais: "PE".to_string(),
            },
            commercial_name: None,
            phone: None,
            email: None,
        },
        customer: Customer {
            tipo_doc: "1".to_string(),
            num_doc: "12345678".to_string(),
            razon_social: "CLIENTE DE PRUEBA".to_string(),
            address: None,
        },
        lines: vec![InvoiceLine {
            description: "SERVICIO DE PRUEBA ALIHEI-RS".to_string(),
            unit_code: "ZZ".to_string(),
            quantity: "1".to_string(),
            unit_value: "100.00".to_string(),
            igv_percent: "18".to_string(),
            tax_exemption_reason_code: "10".to_string(),
            reference_unit_value: None,
            icbper_amount: None,
            discount_amount: None,
            discount_code: None,
            isc: None,
            product_code: None,
        }],
        payment_term: alihei_rs::ubl::PaymentTerm::Cash,
        detraction: None,
        global_discount_amount: None,
        global_discount_code: None,
        perception: None,
    };

    let signed = alihei_rs::xmldsig::sign_ubl(&invoice.to_xml().unwrap(), cert_der_base64, key_pem)
        .expect("firma fallida");
    let file_stem = format!("{ruc}-03-B001-{numero}");
    (file_stem, signed)
}

#[tokio::main]
async fn main() {
    let ruc = "20000000001";
    let base = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() % 1_000_000;
    let numero1 = base.to_string();
    let numero2 = (base + 1).to_string();

    let (cert_der_base64, key_pem) = load_cert_and_key();
    let doc1 = boleta(ruc, &numero1, &cert_der_base64, &key_pem);
    let doc2 = boleta(ruc, &numero2, &cert_der_base64, &key_pem);

    // El WSDL no documenta una convencion propia para el nombre del
    // paquete; se prueba reutilizando el nombre del primer comprobante
    // que contiene (como hace `sendBill` con un unico comprobante).
    let pack_file_name = format!("{}.zip", doc1.0);
    println!("Enviando {pack_file_name} (sendPack, 2 boletas) a SUNAT BETA...");

    let ticket = match soap::send_pack(
        soap::BETA_ENDPOINT,
        &format!("{ruc}MODDATOS"),
        "moddatos",
        &pack_file_name,
        &[doc1, doc2],
    )
    .await
    {
        Ok(ticket) => {
            println!("Ticket recibido: {ticket}");
            ticket
        }
        Err(e) => {
            println!("SUNAT rechazo el sendPack: {e}");
            return;
        }
    };

    for intento in 1..=10 {
        sleep(Duration::from_secs(3)).await;
        println!("Consultando ticket (intento {intento})...");
        match soap::get_status(soap::BETA_ENDPOINT, &format!("{ruc}MODDATOS"), "moddatos", &ticket).await {
            Ok(TicketStatus::Pending) => continue,
            Ok(TicketStatus::Processed { status_code, result }) => {
                println!("Procesado [{status_code}]. CDR {}:", result.cdr_file_name);
                println!("{}", result.cdr_xml);
                return;
            }
            Ok(TicketStatus::Unknown(code)) => {
                println!("Codigo de estado desconocido: {code}");
                return;
            }
            Err(e) => {
                println!("ERROR consultando el ticket: {e}");
                return;
            }
        }
    }
    println!("El ticket sigue pendiente tras varios intentos.");
}
