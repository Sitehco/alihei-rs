//! Prueba de extremo a extremo para Nota de Credito/Debito: construirla,
//! firmarla, y verificar que el XML resultante es valido.

use alihei_rs::note::{Line, Note, NoteKind};
use alihei_rs::ubl::{Address, Customer, Issuer};
use std::fs;

fn sample_credit_note() -> Note {
    Note {
        kind: NoteKind::Credit,
        serie: "FC01".to_string(),
        numero: "1".to_string(),
        issue_date: "2026-12-18".to_string(),
        issue_time: "10:00:00".to_string(),
        currency_code: "PEN".to_string(),
        reason_code: "01".to_string(),
        reason_description: "ANULACION DE LA OPERACION".to_string(),
        reference_document_type_code: "01".to_string(),
        reference_document_series: "F001".to_string(),
        reference_document_number: "1".to_string(),
        issuer: Issuer {
            ruc: "20123456789".to_string(),
            razon_social: "ALIHEI SAC".to_string(),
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
            num_doc: "20608888889".to_string(),
            razon_social: "CLIENTE DE PRUEBA SAC".to_string(),
            address: None,
        },
        lines: vec![Line {
            description: "SERVICIO DE PRUEBA".to_string(),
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
    }
}

#[test]
fn builds_and_signs_a_valid_credit_note() {
    let note = sample_credit_note();
    let unsigned_xml = note.to_xml().unwrap();

    let doc = roxmltree::Document::parse(&unsigned_xml).expect("UBL generado invalido");
    assert_eq!(doc.root_element().tag_name().name(), "CreditNote");
    assert!(unsigned_xml.contains("<cbc:ID>FC01-1</cbc:ID>"));
    assert!(unsigned_xml.contains("<cbc:ReferenceID>F001-1</cbc:ReferenceID>"));
    assert!(unsigned_xml.contains("<cbc:DocumentTypeCode>01</cbc:DocumentTypeCode>"));
    assert!(unsigned_xml.contains("<cac:CreditNoteLine>"));
    assert!(unsigned_xml.contains("<cbc:CreditedQuantity"));

    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let cert_pem = fs::read_to_string(format!("{dir}/cert.pem")).unwrap();
    let key_pem = fs::read_to_string(format!("{dir}/key.pem")).unwrap();
    let cert_der_base64: String = cert_pem.lines().filter(|l| !l.starts_with("-----")).collect();

    let signed_xml = alihei_rs::xmldsig::sign_ubl(&unsigned_xml, &cert_der_base64, &key_pem)
        .expect("la firma no deberia fallar");

    let signed_doc = roxmltree::Document::parse(&signed_xml).expect("XML firmado invalido");
    assert_eq!(signed_doc.root_element().tag_name().name(), "CreditNote");
    assert!(signed_xml.contains("<ds:Signature"));
    assert!(signed_xml.contains("<cbc:PayableAmount currencyID=\"PEN\">118.00</cbc:PayableAmount>"));
}

#[test]
fn debit_note_uses_debit_note_tags() {
    let mut note = sample_credit_note();
    note.kind = NoteKind::Debit;
    note.reason_code = "01".to_string();
    note.reason_description = "INTERESES POR MORA".to_string();

    let xml = note.to_xml().unwrap();
    let doc = roxmltree::Document::parse(&xml).expect("UBL generado invalido");
    assert_eq!(doc.root_element().tag_name().name(), "DebitNote");
    assert!(xml.contains("<cac:DebitNoteLine>"));
    assert!(xml.contains("<cbc:DebitedQuantity"));
}
