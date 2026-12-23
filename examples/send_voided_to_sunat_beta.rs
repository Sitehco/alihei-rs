//! Prueba manual, en vivo, contra el ambiente BETA real de SUNAT: anula
//! una Factura (ya inexistente en BETA, SUNAT igual acepta la
//! comunicacion de baja) via `sendSummary` y consulta el ticket con
//! `getStatus` hasta obtener el CDR.
//!
//! `cargo run --example send_voided_to_sunat_beta`

use alihei_rs::soap::{self, TicketStatus};
use alihei_rs::ubl::{Address, Issuer};
use alihei_rs::voided::{Voided, VoidedDetail};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::sleep;

#[tokio::main]
async fn main() {
    let ruc = "20000000001";
    let correlativo = format!(
        "{:03}",
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() % 1000
    );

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

    let voided = Voided {
        correlativo: correlativo.clone(),
        generation_date: "2026-12-19".to_string(),
        communication_date: "2026-12-20".to_string(),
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
        details: vec![VoidedDetail {
            document_type_code: "01".to_string(),
            series: "F001".to_string(),
            correlativo: "1".to_string(),
            reason: "Error en el RUC del cliente".to_string(),
        }],
    };

    let signed = alihei_rs::xmldsig::sign_ubl(&voided.to_xml(), &cert_der_base64, &key_pem)
        .expect("firma de la baja fallida");
    let file_stem = voided.file_stem();
    println!("Enviando {file_stem}.zip (Comunicacion de Baja) a SUNAT BETA...");
    let ticket = match soap::send_summary(
        soap::BETA_ENDPOINT,
        &format!("{ruc}MODDATOS"),
        "moddatos",
        &file_stem,
        &signed,
    )
    .await
    {
        Ok(ticket) => {
            println!("Ticket recibido: {ticket}");
            ticket
        }
        Err(e) => {
            println!("ERROR enviando la baja: {e}");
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
