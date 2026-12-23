//! Prueba de compatibilidad: el digest y el SignatureValue que produce
//! `alihei_rs::xmldsig::sign_ubl` deben coincidir byte a byte con los que
//! produjo la referencia PHP para el mismo certificado y el mismo XML sin
//! firmar. RSA PKCS#1 v1.5 es determinista, asi que si ambos SignatureValue
//! coinciden, se probo que todo el pipeline (canonicalizacion C14N, SHA-1,
//! RSA-SHA1) es compatible con lo que SUNAT ya acepta hoy via esa referencia.

use std::fs;

fn pem_to_der_base64(pem: &str) -> String {
    pem.lines()
        .filter(|line| !line.starts_with("-----"))
        .collect::<Vec<_>>()
        .join("")
}

fn extract_tag<'a>(xml: &'a str, tag: &str) -> &'a str {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open).unwrap_or_else(|| panic!("no se encontro <{tag}>")) + open.len();
    let end = xml[start..].find(&close).unwrap_or_else(|| panic!("no se encontro </{tag}>"));
    &xml[start..start + end]
}

#[test]
fn digest_and_signature_match_reference_php_output() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let unsigned_xml = fs::read_to_string(format!("{dir}/unsigned.xml")).unwrap();
    let cert_pem = fs::read_to_string(format!("{dir}/cert.pem")).unwrap();
    let key_pem = fs::read_to_string(format!("{dir}/key.pem")).unwrap();
    let reference_signed_xml = fs::read_to_string(format!("{dir}/signed.xml")).unwrap();

    let cert_der_base64 = pem_to_der_base64(&cert_pem);

    let our_signed_xml =
        alihei_rs::xmldsig::sign_ubl(&unsigned_xml, &cert_der_base64, &key_pem)
            .expect("la firma no deberia fallar");

    let expected_digest = extract_tag(&reference_signed_xml, "ds:DigestValue");
    let expected_signature = extract_tag(&reference_signed_xml, "ds:SignatureValue");

    let our_digest = extract_tag(&our_signed_xml, "ds:DigestValue");
    let our_signature = extract_tag(&our_signed_xml, "ds:SignatureValue");

    assert_eq!(
        our_digest, expected_digest,
        "el DigestValue (C14N + SHA1 del documento) no coincide con el de la referencia PHP"
    );
    assert_eq!(
        our_signature, expected_signature,
        "el SignatureValue (RSA-SHA1 sobre el SignedInfo canonicalizado) no coincide con el de la referencia PHP"
    );
}
