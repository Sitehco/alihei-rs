//! Construye y firma una Guia de Remision Remitente (tipoDoc "09"),
//! modalidad de traslado privada (vehiculo propio + chofer).
//!
//! NO la envia por SOAP: se probo en vivo contra `soap::GRE_BETA_ENDPOINT`
//! (el mismo `billService` que usan Factura/Nota) y SUNAT rechaza
//! cualquier Guia de Remision por ese canal con el fault 1085 ("Debe
//! enviar las guias de remision por el nuevo sistema de recepcion de
//! guias electronicas"), sin importar el formato UBL usado -- ver
//! `src/despatch.rs` para el detalle completo de esa prueba. Enviarla de
//! verdad requiere `crate::gre_rest` (API REST de GRE 2.0): ver
//! `examples/check_gre_rest_endpoint.rs`.
//!
//! `cargo run --example send_despatch_to_sunat_beta`

use alihei_rs::despatch::{Despatch, DespatchDetail, Direction, Driver, Shipment, Vehicle};
use alihei_rs::ubl::{Address, Customer, Issuer};

fn main() {
    let ruc = "20000000001";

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

    let despatch = Despatch {
        serie: "T001".to_string(),
        numero: "1".to_string(),
        issue_date: "2026-12-18".to_string(),
        issue_time: "10:00:00".to_string(),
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
        recipient: Customer {
            tipo_doc: "6".to_string(),
            num_doc: "20000000001".to_string(),
            razon_social: "CLIENTE DE PRUEBA SAC".to_string(),
            address: None,
        },
        shipment: Shipment {
            transfer_reason_code: "01".to_string(),
            transfer_description: None,
            gross_weight: "150.500".to_string(),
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
                address: "AV. SIEMPRE VIVA 123".to_string(),
            },
            arrival: Direction {
                ubigeo: "150102".to_string(),
                address: "AV. DESTINO 456".to_string(),
            },
        },
        details: vec![DespatchDetail {
            code: "ITEM001".to_string(),
            description: "BOLSAS DE CEMENTO".to_string(),
            unit_code: "ZZ".to_string(),
            quantity: "10".to_string(),
            sunat_product_code: None,
        }],
    };

    let xml = despatch.to_xml().unwrap();
    let signed = alihei_rs::xmldsig::sign_ubl(&xml, &cert_der_base64, &key_pem)
        .expect("firma de guia fallida");

    println!("Guia de Remision generada y firmada correctamente ({} bytes).", signed.len());
    println!("No se envia: SUNAT exige la API REST de GRE 2.0 para este tipo de documento (ver comentario de este archivo).");
}
