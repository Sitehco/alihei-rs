//! Prueba manual, en vivo, contra el ambiente BETA real de SUNAT: primero
//! emite una Factura, luego una Nota de Credito que la anula, usando las
//! credenciales publicas de pruebas (MODDATOS/moddatos, RUC 20000000001).
//!
//! `cargo run --example send_note_to_sunat_beta`

use alihei_rs::note::{Line, Note, NoteKind};
use alihei_rs::soap;
use alihei_rs::ubl::{Address, Customer, Invoice, InvoiceLine, Issuer};
use std::time::{SystemTime, UNIX_EPOCH};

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

#[tokio::main]
async fn main() {
    let ruc = "20000000001";
    let numero = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        % 100_000_000)
        .to_string();

    let (cert_der_base64, key_pem) = load_cert_and_key();

    // 1. Emitir la Factura que luego se anulara.
    let invoice = Invoice {
        document_type_code: "01".to_string(),
        serie: "F001".to_string(),
        numero: numero.clone(),
        issue_date: "2026-12-18".to_string(),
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
            tipo_doc: "6".to_string(),
            num_doc: "20000000001".to_string(),
            razon_social: "CLIENTE DE PRUEBA SAC".to_string(),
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

    let signed_invoice = alihei_rs::xmldsig::sign_ubl(&invoice.to_xml().unwrap(), &cert_der_base64, &key_pem)
        .expect("firma de factura fallida");
    let invoice_file_stem = format!("{ruc}-01-F001-{numero}");
    println!("Enviando {invoice_file_stem}.zip (Factura) a SUNAT BETA...");
    match soap::send_bill(
        soap::BETA_ENDPOINT,
        &format!("{ruc}MODDATOS"),
        "moddatos",
        &invoice_file_stem,
        &signed_invoice,
    )
    .await
    {
        Ok(result) => println!("Factura: CDR {}", result.cdr_file_name),
        Err(e) => {
            println!("ERROR enviando la factura: {e}");
            return;
        }
    }

    // 2. Emitir la Nota de Credito que la anula (motivo "01").
    let note = Note {
        kind: NoteKind::Credit,
        serie: "FC01".to_string(),
        numero: numero.clone(),
        issue_date: "2026-12-18".to_string(),
        issue_time: "10:05:00".to_string(),
        currency_code: "PEN".to_string(),
        reason_code: "01".to_string(),
        reason_description: "ANULACION DE LA OPERACION".to_string(),
        reference_document_type_code: "01".to_string(),
        reference_document_series: "F001".to_string(),
        reference_document_number: numero.clone(),
        issuer: invoice.issuer,
        customer: invoice.customer,
        lines: vec![Line {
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
    };

    let signed_note = alihei_rs::xmldsig::sign_ubl(&note.to_xml().unwrap(), &cert_der_base64, &key_pem)
        .expect("firma de nota fallida");
    let note_file_stem = format!("{ruc}-07-FC01-{numero}");
    println!("Enviando {note_file_stem}.zip (Nota de Credito) a SUNAT BETA...");
    match soap::send_bill(
        soap::BETA_ENDPOINT,
        &format!("{ruc}MODDATOS"),
        "moddatos",
        &note_file_stem,
        &signed_note,
    )
    .await
    {
        Ok(result) => {
            println!("Nota de Credito: CDR {}", result.cdr_file_name);
            println!("{}", result.cdr_xml);
        }
        Err(e) => println!("ERROR enviando la nota: {e}"),
    }
}
