use alihei_rs::summary::{Summary, SummaryDetail};
use alihei_rs::ubl::{Address, Issuer};
use alihei_rs::voided::{Voided, VoidedDetail};
use alihei_rs::xmldsig::sign_ubl;
use std::fs;

fn issuer() -> Issuer {
    Issuer {
        ruc: "20000000001".to_string(),
        razon_social: "EMPRESA DE PRUEBA SAC".to_string(),
        address: Address {
            ubigeo: "150101".to_string(),
            cod_local: "0000".to_string(),
            provincia: "LIMA".to_string(),
            departamento: "LIMA".to_string(),
            distrito: "LIMA".to_string(),
            direccion: "AV. PRUEBA 123".to_string(),
            codigo_pais: "PE".to_string(),
        },
        commercial_name: None,
        phone: None,
        email: None,
    }
}

fn sign(xml: &str) -> String {
    let cert = fs::read_to_string("tests/fixtures/cert.pem").unwrap();
    let key = fs::read_to_string("tests/fixtures/key.pem").unwrap();
    let cert_der_b64: String = cert.lines().filter(|l| !l.starts_with("-----")).collect();
    sign_ubl(xml, &cert_der_b64, &key).expect("firma debe funcionar")
}

#[test]
fn builds_and_signs_a_valid_summary() {
    let summary = Summary {
        correlativo: "1".to_string(),
        generation_date: "2026-12-20".to_string(),
        summary_date: "2026-12-20".to_string(),
        currency_code: "PEN".to_string(),
        issuer: issuer(),
        details: vec![SummaryDetail {
            document_type_code: "03".to_string(),
            series_number: "B001-1".to_string(),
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

    assert_eq!(summary.xml_id(), "RC-20261220-1");
    assert_eq!(summary.file_stem(), "20000000001-RC-20261220-1");

    let xml = summary.to_xml().unwrap();
    assert!(xml.contains("<cbc:ID>RC-20261220-1</cbc:ID>"));
    assert!(xml.contains("<cbc:ID>B001-1</cbc:ID>"));
    assert!(xml.contains("118.00"));
    // SUNAT BETA rechaza el resumen con el error 2992 sin este `cbc:Percent`
    // en el `TaxSubtotal` del IGV.
    assert!(xml.contains("<cbc:Percent>18.00</cbc:Percent><cac:TaxScheme><cbc:ID>1000</cbc:ID>"));

    let signed = sign(&xml);
    assert!(signed.contains("<ds:SignatureValue>"));
}

#[test]
fn summary_omits_percent_when_igv_percent_is_not_informed() {
    let mut summary = Summary {
        correlativo: "1".to_string(),
        generation_date: "2026-12-20".to_string(),
        summary_date: "2026-12-20".to_string(),
        currency_code: "PEN".to_string(),
        issuer: issuer(),
        details: vec![SummaryDetail {
            document_type_code: "03".to_string(),
            series_number: "B001-1".to_string(),
            customer_document_type_code: "1".to_string(),
            customer_document_number: "12345678".to_string(),
            reference_document: None,
            status_code: "1".to_string(),
            total: "118.00".to_string(),
            taxable_amount: "100.00".to_string(),
            exonerated_amount: "0.00".to_string(),
            unaffected_amount: "0.00".to_string(),
            igv_amount: "18.00".to_string(),
            igv_percent: String::new(),
        }],
    };
    let xml = summary.to_xml().unwrap();
    assert!(!xml.contains("cbc:Percent"));

    summary.details[0].igv_percent = "18".to_string();
    let xml = summary.to_xml().unwrap();
    assert!(xml.contains("cbc:Percent"));
}

#[test]
fn builds_and_signs_a_valid_voided() {
    let voided = Voided {
        correlativo: "1".to_string(),
        generation_date: "2026-12-20".to_string(),
        communication_date: "2026-12-21".to_string(),
        issuer: issuer(),
        details: vec![VoidedDetail {
            document_type_code: "01".to_string(),
            series: "F001".to_string(),
            correlativo: "1".to_string(),
            reason: "Error en el RUC del cliente".to_string(),
        }],
    };

    assert_eq!(voided.xml_id(), "RA-20261221-1");
    assert_eq!(voided.file_stem(), "20000000001-RA-20261221-1");

    let xml = voided.to_xml();
    assert!(xml.contains("<sac:DocumentSerialID>F001</sac:DocumentSerialID>"));
    assert!(xml.contains("<sac:DocumentNumberID>1</sac:DocumentNumberID>"));

    let signed = sign(&xml);
    assert!(signed.contains("<ds:SignatureValue>"));
}
