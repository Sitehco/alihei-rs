//! Prueba manual, en vivo, contra el ambiente BETA real de SUNAT: envia un
//! Resumen Diario de una Boleta (reporte de alta) via `sendSummary` y
//! consulta el ticket resultante con `getStatus` hasta que SUNAT termine
//! de procesarlo, imprimiendo el CDR final.
//!
//! `cargo run --example send_summary_to_sunat_beta`

use alihei_rs::soap::{self, TicketStatus};
use alihei_rs::summary::{Summary, SummaryDetail};
use alihei_rs::ubl::{Address, Issuer};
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

    let summary = Summary {
        correlativo: correlativo.clone(),
        generation_date: "2026-12-20".to_string(),
        summary_date: "2026-12-20".to_string(),
        currency_code: "PEN".to_string(),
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
        details: vec![SummaryDetail {
            document_type_code: "03".to_string(),
            series_number: format!("B001-{correlativo}"),
            customer_document_type_code: "1".to_string(),
            customer_document_number: "12345678".to_string(),
            reference_document: None,
            status_code: "1".to_string(),
            total: "118.00".to_string(),
            taxable_amount: "100.00".to_string(),
            exonerated_amount: "0.00".to_string(),
            unaffected_amount: "0.00".to_string(),
            igv_amount: "18.00".to_string(),
            igv_percent: "18".to_string(),
        }],
    };

    let signed = alihei_rs::xmldsig::sign_ubl(&summary.to_xml().unwrap(), &cert_der_base64, &key_pem)
        .expect("firma del resumen fallida");
    let file_stem = summary.file_stem();
    println!("Enviando {file_stem}.zip (Resumen Diario) a SUNAT BETA...");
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
            println!("ERROR enviando el resumen: {e}");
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
    println!("El ticket sigue pendiente tras varios intentos; SUNAT BETA puede tardar mas en procesar resumenes.");
}
