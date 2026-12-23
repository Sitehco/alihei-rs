//! Prueba manual, en vivo, contra el ambiente BETA real de SUNAT: una
//! Factura con ICBPER en una linea, descuento POR ITEM (catalogo 53,
//! codigo "00") en otra, y descuento global (catalogo 53, codigo "02")
//! sobre el total gravado.
//!
//! `cargo run --example send_icbper_discount_to_sunat_beta`

use alihei_rs::soap;
use alihei_rs::ubl::{Address, Customer, Invoice, InvoiceLine, Issuer};
use std::time::{SystemTime, UNIX_EPOCH};

#[tokio::main]
async fn main() {
    let ruc = "20000000001";
    let numero = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        % 100_000_000)
        .to_string();

    let invoice = Invoice {
        document_type_code: "01".to_string(),
        serie: "F001".to_string(),
        numero: numero.clone(),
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
            tipo_doc: "6".to_string(),
            num_doc: "20000000001".to_string(),
            razon_social: "CLIENTE DE PRUEBA SAC".to_string(),
            address: None,
        },
        lines: vec![
            InvoiceLine {
                description: "PRODUCTO CON BOLSA PLASTICA".to_string(),
                unit_code: "ZZ".to_string(),
                quantity: "2".to_string(),
                unit_value: "50.00".to_string(),
                igv_percent: "18".to_string(),
                tax_exemption_reason_code: "10".to_string(),
                reference_unit_value: None,
                icbper_amount: Some("1.00".to_string()),
                discount_amount: None,
                discount_code: None,
            isc: None,
            product_code: None,
            },
            InvoiceLine {
                description: "PRODUCTO CON DESCUENTO POR ITEM".to_string(),
                unit_code: "ZZ".to_string(),
                quantity: "1".to_string(),
                unit_value: "50.00".to_string(),
                igv_percent: "18".to_string(),
                tax_exemption_reason_code: "10".to_string(),
                reference_unit_value: None,
                icbper_amount: None,
                discount_amount: Some("5.00".to_string()),
                discount_code: Some("00".to_string()),
                isc: None,
                product_code: None,
            },
        ],
        payment_term: alihei_rs::ubl::PaymentTerm::Cash,
        detraction: None,
        global_discount_amount: Some("10.00".to_string()),
        global_discount_code: Some("02".to_string()),
        perception: None,
    };

    let unsigned_xml = invoice.to_xml().unwrap();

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

    let signed_xml = alihei_rs::xmldsig::sign_ubl(&unsigned_xml, &cert_der_base64, &key_pem)
        .expect("firma fallida");

    let file_stem = format!("{ruc}-01-F001-{numero}");
    println!("Enviando {file_stem}.zip (ICBPER + descuento global) a SUNAT BETA...");

    match soap::send_bill(
        soap::BETA_ENDPOINT,
        &format!("{ruc}MODDATOS"),
        "moddatos",
        &file_stem,
        &signed_xml,
    )
    .await
    {
        Ok(result) => {
            println!("CDR recibido: {}", result.cdr_file_name);
            println!("{}", result.cdr_xml);
        }
        Err(e) => {
            println!("ERROR: {e}");
        }
    }
}
