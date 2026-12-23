//! Prueba manual, en vivo, contra el ambiente BETA real de SUNAT: una
//! Factura sujeta a Detraccion (SPOT, catalogo SUNAT 54).
//!
//! `cargo run --example send_detraction_to_sunat_beta`

use alihei_rs::soap;
use alihei_rs::ubl::{Address, Customer, Detraction, Invoice, InvoiceLine, Issuer};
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
        // Catalogo SUNAT 51: "1001" (Operacion Sujeta a Detraccion).
        operation_type_code: "1001".to_string(),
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
            description: "SERVICIO SUJETO A DETRACCION".to_string(),
            unit_code: "ZZ".to_string(),
            quantity: "1".to_string(),
            unit_value: "200.00".to_string(),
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
        // Mismo payload que `CpeEmissionDetractionTest::detractionPayload()`
        // en apis.admin (ya probado contra reglas reales de SUNAT): monto
        // 236.00 x 12% = 28.32, calculado sobre el TOTAL (IGV incluido),
        // no sobre el valor de venta de la linea.
        detraction: Some(Detraction {
            code: "001".to_string(),
            percent: "12".to_string(),
            amount: "28.32".to_string(),
            bank_account: "00-000-000000".to_string(),
            payment_method_code: "001".to_string(),
        }),
        global_discount_amount: None,
        global_discount_code: None,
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
    println!("Enviando {file_stem}.zip (Detraccion) a SUNAT BETA...");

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
