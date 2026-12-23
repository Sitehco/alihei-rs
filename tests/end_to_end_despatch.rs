use alihei_rs::despatch::{Carrier, Despatch, DespatchDetail, Direction, Driver, Shipment, Vehicle};
use alihei_rs::ubl::{Address, Customer, Issuer};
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

fn sample_items() -> Vec<DespatchDetail> {
    vec![DespatchDetail {
        code: "ITEM001".to_string(),
        description: "Bolsas de cemento".to_string(),
        unit_code: "ZZ".to_string(),
        quantity: "10".to_string(),
        sunat_product_code: None,
    }]
}

fn sample_despatch_private() -> Despatch {
    Despatch {
        serie: "T001".to_string(),
        numero: "1".to_string(),
        issue_date: "2026-12-18".to_string(),
        issue_time: "10:00:00".to_string(),
        issuer: issuer(),
        recipient: Customer {
            tipo_doc: "6".to_string(),
            num_doc: "20000000001".to_string(),
            razon_social: "CLIENTE DE PRUEBA SAC".to_string(),
            address: None,
        },
        shipment: Shipment {
            transfer_reason_code: "01".to_string(),
            transfer_description: None,
            gross_weight: "150.5".to_string(),
            weight_unit_code: "KGM".to_string(),
            total_packages: Some("1".to_string()),
            transport_mode_code: "02".to_string(),
            transfer_start_date: "2026-12-18".to_string(),
            carrier: None,
            vehicle: Some(Vehicle {
                plate: "ABC-123".to_string(),
                circulation_permit: None,
            }),
            drivers: vec![Driver {
                kind: "Principal".to_string(),
                document_type_code: "1".to_string(),
                document_number: "12345678".to_string(),
                first_name: "JUAN".to_string(),
                last_name: "PEREZ".to_string(),
                license: "Q12345678".to_string(),
            }],
            departure: Direction {
                ubigeo: "150101".to_string(),
                address: "AV. PRUEBA 123".to_string(),
            },
            arrival: Direction {
                ubigeo: "150102".to_string(),
                address: "AV. DESTINO 456".to_string(),
            },
        },
        details: sample_items(),
    }
}

#[test]
fn builds_and_signs_a_valid_despatch_with_private_transport() {
    let despatch = sample_despatch_private();
    let xml = despatch.to_xml().unwrap();

    assert!(xml.contains("<cbc:ID>T001-1</cbc:ID>"));
    assert!(xml.contains(">09<"));
    assert!(xml.contains("<cbc:ID>ABC-123</cbc:ID>"));
    assert!(xml.contains("<cbc:FirstName>JUAN</cbc:FirstName>"));
    assert!(xml.contains("150.500"));
    assert!(!xml.contains("CarrierParty"));

    let cert = fs::read_to_string("tests/fixtures/cert.pem").unwrap();
    let key = fs::read_to_string("tests/fixtures/key.pem").unwrap();
    let cert_der_b64: String = cert.lines().filter(|l| !l.starts_with("-----")).collect();
    let signed = sign_ubl(&xml, &cert_der_b64, &key).expect("firma debe funcionar");
    assert!(signed.contains("<ds:SignatureValue>"));
}

#[test]
fn builds_a_despatch_with_public_transport() {
    let mut despatch = sample_despatch_private();
    despatch.shipment.transport_mode_code = "01".to_string();
    despatch.shipment.vehicle = None;
    despatch.shipment.drivers = vec![];
    despatch.shipment.carrier = Some(Carrier {
        document_type_code: "6".to_string(),
        document_number: "20111111111".to_string(),
        name: "TRANSPORTES DE PRUEBA SAC".to_string(),
        mtc_registration_number: Some("MTC-001".to_string()),
    });

    let xml = despatch.to_xml().unwrap();
    assert!(xml.contains("<cac:CarrierParty>"));
    assert!(xml.contains("<cbc:CompanyID>MTC-001</cbc:CompanyID>"));
    assert!(!xml.contains("DriverPerson"));
}
