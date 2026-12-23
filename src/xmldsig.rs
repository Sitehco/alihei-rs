//! Firma XML-DSig "enveloped" al estilo SUNAT: la misma combinacion que usa
//! la referencia PHP -> C14N (no exclusive) + SHA-1 + RSA-SHA1, con el
//! <ds:Signature> insertado dentro del primer <ext:ExtensionContent>
//! vacio del documento UBL.

use crate::c14n::{canonicalize, canonicalize_exclusive, canonicalize_with_comments};
use base64::{engine::general_purpose::STANDARD, Engine};
use rsa::{
    pkcs1::DecodeRsaPublicKey, pkcs8::DecodePrivateKey, Pkcs1v15Sign, RsaPrivateKey, RsaPublicKey,
};
use sha1::{Digest as _, Sha1};
use sha2::{Sha256, Sha512};

const EXT_CONTENT_PLACEHOLDER_OPEN: &str = "<ext:ExtensionContent>";
const EXT_CONTENT_PLACEHOLDER_CLOSE: &str = "</ext:ExtensionContent>";
const SIGNATURE_ID: &str = "GREENTER-SIGN";

/// Metodos de canonicalizacion que `verify_signed_xml` sabe reproducir.
/// Esta libreria firma siempre con el primero (igual que la referencia PHP), pero
/// un CDR real de SUNAT no necesariamente lo usa -- ver doc de
/// `verify_signed_xml`.
const C14N: &str = "http://www.w3.org/TR/2001/REC-xml-c14n-20010315";
const C14N_WITH_COMMENTS: &str = "http://www.w3.org/TR/2001/REC-xml-c14n-20010315#WithComments";
const EXC_C14N: &str = "http://www.w3.org/2001/10/xml-exc-c14n#";
const EXC_C14N_WITH_COMMENTS: &str = "http://www.w3.org/2001/10/xml-exc-c14n#WithComments";

const DIGEST_SHA1: &str = "http://www.w3.org/2000/09/xmldsig#sha1";
const DIGEST_SHA256: &str = "http://www.w3.org/2001/04/xmlenc#sha256";
const DIGEST_SHA512: &str = "http://www.w3.org/2001/04/xmlenc#sha512";

const SIGNATURE_RSA_SHA1: &str = "http://www.w3.org/2000/09/xmldsig#rsa-sha1";
const SIGNATURE_RSA_SHA256: &str = "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256";
const SIGNATURE_RSA_SHA512: &str = "http://www.w3.org/2001/04/xmldsig-more#rsa-sha512";

fn is_canonicalization_algorithm(algorithm: &str) -> bool {
    matches!(algorithm, C14N | C14N_WITH_COMMENTS | EXC_C14N | EXC_C14N_WITH_COMMENTS)
}

fn canonicalize_by_algorithm(algorithm: &str, node: roxmltree::Node) -> Result<String, SignError> {
    match algorithm {
        C14N => Ok(canonicalize(node)),
        C14N_WITH_COMMENTS => Ok(canonicalize_with_comments(node, true)),
        EXC_C14N => Ok(canonicalize_exclusive(node, false)),
        EXC_C14N_WITH_COMMENTS => Ok(canonicalize_exclusive(node, true)),
        other => Err(SignError::Verify(format!(
            "metodo de canonicalizacion no soportado: {other}"
        ))),
    }
}

fn digest_bytes(algorithm: &str, data: &[u8]) -> Result<Vec<u8>, SignError> {
    match algorithm {
        DIGEST_SHA1 => Ok(Sha1::digest(data).to_vec()),
        DIGEST_SHA256 => Ok(Sha256::digest(data).to_vec()),
        DIGEST_SHA512 => Ok(Sha512::digest(data).to_vec()),
        other => Err(SignError::Verify(format!(
            "algoritmo de digest no soportado: {other}"
        ))),
    }
}

/// El digest que hay que hashear antes de verificar la firma RSA es el de
/// la familia que el propio `SignatureMethod` declara (rsa-sha1 -> SHA-1,
/// etc), sin relacion con el `DigestMethod` de la `Reference` (ese digest
/// es del contenido referenciado, no de `SignedInfo`).
fn digest_algorithm_for_signature(signature_algorithm: &str) -> Result<&'static str, SignError> {
    match signature_algorithm {
        SIGNATURE_RSA_SHA1 => Ok(DIGEST_SHA1),
        SIGNATURE_RSA_SHA256 => Ok(DIGEST_SHA256),
        SIGNATURE_RSA_SHA512 => Ok(DIGEST_SHA512),
        other => Err(SignError::Verify(format!(
            "algoritmo de firma no soportado: {other}"
        ))),
    }
}

fn verify_rsa(
    signature_algorithm: &str,
    public_key: &RsaPublicKey,
    hashed: &[u8],
    signature: &[u8],
) -> Result<bool, SignError> {
    match signature_algorithm {
        SIGNATURE_RSA_SHA1 => Ok(public_key.verify(Pkcs1v15Sign::new::<Sha1>(), hashed, signature).is_ok()),
        SIGNATURE_RSA_SHA256 => {
            Ok(public_key.verify(Pkcs1v15Sign::new::<Sha256>(), hashed, signature).is_ok())
        }
        SIGNATURE_RSA_SHA512 => {
            Ok(public_key.verify(Pkcs1v15Sign::new::<Sha512>(), hashed, signature).is_ok())
        }
        other => Err(SignError::Verify(format!(
            "algoritmo de firma no soportado: {other}"
        ))),
    }
}

#[derive(Debug)]
pub enum SignError {
    Xml(String),
    Key(String),
    NoEmptyExtensionContent,
    Pfx(String),
    /// Error al verificar una firma ajena (`verify_signed_xml`): XML sin
    /// `ds:Signature`/campos esperados, certificado invalido, etc. --
    /// distinto de "firma invalida" (eso es un `Ok(false)`, no un `Err`).
    Verify(String),
}

impl std::fmt::Display for SignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SignError::Xml(e) => write!(f, "error de XML: {e}"),
            SignError::Key(e) => write!(f, "error de llave privada: {e}"),
            SignError::NoEmptyExtensionContent => {
                write!(f, "no se encontro un <ext:ExtensionContent> vacio donde insertar la firma")
            }
            SignError::Pfx(e) => write!(f, "error leyendo el .pfx: {e}"),
            SignError::Verify(e) => write!(f, "no se pudo verificar la firma: {e}"),
        }
    }
}

impl std::error::Error for SignError {}

/// Firma `unsigned_xml` (un comprobante UBL con un <ext:ExtensionContent>
/// vacio ya presente, tal como lo arma la referencia PHP antes de firmar)
/// usando el certificado y la llave privada dados (PEM).
///
/// Devuelve el XML final con el <ds:Signature> insertado.
pub fn sign_ubl(
    unsigned_xml: &str,
    certificate_der_base64: &str,
    private_key_pem: &str,
) -> Result<String, SignError> {
    let doc = roxmltree::Document::parse(unsigned_xml).map_err(|e| SignError::Xml(e.to_string()))?;
    let root = doc.root_element();

    // 1. Digest del documento completo (Reference URI=""), canonicalizado
    //    ANTES de insertar la firma (equivalente a la transformada
    //    enveloped-signature cuando la firma todavia no existe).
    let canonical_doc = canonicalize(root);
    let mut hasher = Sha1::new();
    hasher.update(canonical_doc.as_bytes());
    let digest_value = STANDARD.encode(hasher.finalize());

    // 2. Construir <ds:Signature> con un <ds:SignedInfo> "placeholder" (sin
    //    firmar todavia) e insertarlo en una copia intermedia del documento
    //    completo. La canonicalizacion de <ds:SignedInfo> debe ver el mismo
    //    contexto de namespaces en-scope que tendria una vez insertado de
    //    verdad (default, cac, cbc, ext heredados del documento, mas
    //    xmlns:ds declarado en <ds:Signature>) -- por eso no se puede
    //    canonicalizar un fragmento aislado, hay que canonicalizarlo dentro
    //    del documento real.
    let unsigned_signature_xml = build_signature_xml(&digest_value, "", certificate_der_base64);
    let intermediate_xml = insert_into_empty_extension_content(unsigned_xml, &unsigned_signature_xml)?;
    let intermediate_doc =
        roxmltree::Document::parse(&intermediate_xml).map_err(|e| SignError::Xml(e.to_string()))?;
    let signed_info_node = intermediate_doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "SignedInfo")
        .ok_or_else(|| SignError::Xml("no se encontro ds:SignedInfo".into()))?;
    let canonical_signed_info = canonicalize(signed_info_node);

    let private_key = RsaPrivateKey::from_pkcs8_pem(private_key_pem)
        .map_err(|e| SignError::Key(e.to_string()))?;

    let mut hasher = Sha1::new();
    hasher.update(canonical_signed_info.as_bytes());
    let digest = hasher.finalize();

    let signature_bytes = private_key
        .sign(Pkcs1v15Sign::new::<Sha1>(), &digest)
        .map_err(|e| SignError::Key(e.to_string()))?;
    let signature_value = STANDARD.encode(signature_bytes);

    // 3. Reconstruir el <ds:Signature> final, ahora con el SignatureValue
    //    real, e insertarlo en el primer <ext:ExtensionContent> vacio del
    //    documento original (insercion literal de texto, igual que hace
    //    la referencia PHP via DOM: no se re-serializa el resto del
    //    documento).
    let final_signature_xml = build_signature_xml(&digest_value, &signature_value, certificate_der_base64);

    insert_into_empty_extension_content(unsigned_xml, &final_signature_xml)
}

/// Extrae certificado + llave privada de un archivo `.pfx`/`.p12`
/// (PKCS12), el formato en que SUNAT entrega el certificado digital --
/// `sign_ubl` en cambio espera el certificado ya en DER base64 y la
/// llave ya en PEM PKCS8 (la forma en que la referencia PHP los separa
/// via `openssl pkcs12` antes de firmar). Sin esta funcion, el caller
/// tendria que hacer esa conversion por fuera con una herramienta
/// externa antes de poder usar la libreria. Implementado en Rust puro
/// (crate `p12`), sin depender de OpenSSL nativo (que en Windows sin
/// MSVC Build Tools ya sabemos que es problematico vincular).
///
/// Devuelve `(certificate_der_base64, private_key_pem)`, listo para
/// pasar directo a `sign_ubl`. Si el .pfx trae varios certificados o
/// llaves (poco comun), usa el primero de cada uno.
pub fn load_pfx(pfx_bytes: &[u8], password: &str) -> Result<(String, String), SignError> {
    // `p12_keystore` soporta tanto el esquema moderno (PBES2 + AES-256,
    // el que usa OpenSSL 3 por defecto al exportar un .pfx) como los
    // legacy (3DES/RC4, feature "pbes1", habilitada por defecto) -- a
    // diferencia del crate `p12` que se uso antes de este cambio, que
    // solo entendia los legacy y fallaria con un certificado real
    // exportado hoy en dia.
    let keystore = p12_keystore::KeyStore::from_pkcs12(
        pfx_bytes,
        password,
        p12_keystore::Pkcs12ImportPolicy::Strict,
    )
    .map_err(|e| SignError::Pfx(e.to_string()))?;

    let (_alias, chain) = keystore
        .private_key_chain()
        .ok_or_else(|| SignError::Pfx("el .pfx no trae ninguna llave privada".into()))?;

    let cert = chain
        .certs()
        .first()
        .ok_or_else(|| SignError::Pfx("el .pfx no trae ningun certificado".into()))?;

    let certificate_der_base64 = STANDARD.encode(cert.as_der());
    let private_key_pem = der_to_pem(chain.key().as_der(), "PRIVATE KEY");
    Ok((certificate_der_base64, private_key_pem))
}

/// Envuelve DER en PEM (lineas de 64 caracteres base64), igual que
/// `openssl`. El indexado por bytes es seguro: el alfabeto base64 es
/// puro ASCII, asi que todo limite de 64 cae en un limite de caracter
/// valido.
fn der_to_pem(der: &[u8], label: &str) -> String {
    let body = STANDARD.encode(der);
    let mut out = format!("-----BEGIN {label}-----\n");
    let mut i = 0;
    while i < body.len() {
        let end = (i + 64).min(body.len());
        out.push_str(&body[i..end]);
        out.push('\n');
        i = end;
    }
    out.push_str(&format!("-----END {label}-----\n"));
    out
}

/// Verifica la firma XML-DSig enveloped de un documento YA FIRMADO (p.ej.
/// un CDR recibido de SUNAT) contra el certificado que el propio
/// documento trae en `ds:X509Certificate` -- igual que cualquier
/// verificador real de XML-DSig enveloped: el certificado para verificar
/// viene DENTRO del documento firmado, no se pasa aparte.
///
/// Devuelve `Ok(false)` (no `Err`) si la firma simplemente no es valida
/// para ese documento/certificado; `Err` solo si el documento no trae la
/// estructura minima esperada (`ds:Signature` con sus hijos, certificado
/// parseable) para siquiera intentar la verificacion.
pub fn verify_signed_xml(signed_xml: &str) -> Result<bool, SignError> {
    let doc = roxmltree::Document::parse(signed_xml).map_err(|e| SignError::Xml(e.to_string()))?;

    let signature_node = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "Signature")
        .ok_or_else(|| SignError::Verify("no se encontro ds:Signature".into()))?;

    let find_text = |tag: &str| -> Result<String, SignError> {
        signature_node
            .descendants()
            .find(|n| n.is_element() && n.tag_name().name() == tag)
            .and_then(|n| n.text())
            .map(|t| t.trim().replace(['\n', '\r', ' '], ""))
            .filter(|t| !t.is_empty())
            .ok_or_else(|| SignError::Verify(format!("no se encontro ds:{tag}")))
    };

    let find_algorithm = |tag: &str| -> Result<String, SignError> {
        signature_node
            .descendants()
            .find(|n| n.is_element() && n.tag_name().name() == tag)
            .and_then(|n| n.attribute("Algorithm"))
            .map(|s| s.to_string())
            .ok_or_else(|| SignError::Verify(format!("no se encontro ds:{tag}/@Algorithm")))
    };

    let certificate_der_base64 = find_text("X509Certificate")?;
    let digest_value = find_text("DigestValue")?;
    let signature_value_base64 = find_text("SignatureValue")?;

    // Esta libreria firma siempre con SHA-1/RSA-SHA1 y C14N 1.0 inclusivo
    // (ver modulo), pero un CDR real de SUNAT no necesariamente firma con
    // el mismo metodo: se lee lo que el propio documento declara en vez de
    // asumir un algoritmo fijo.
    let canonicalization_algorithm = find_algorithm("CanonicalizationMethod")?;
    let digest_algorithm = find_algorithm("DigestMethod")?;
    let signature_algorithm = find_algorithm("SignatureMethod")?;

    // La `Reference` puede declarar su propio metodo de canonicalizacion
    // como un `Transform` (ademas de "enveloped-signature"); si no lo
    // hace, el unico que el documento declara es el de
    // `CanonicalizationMethod` (pensado formalmente solo para
    // `SignedInfo`, pero el valor practico por defecto en cualquier
    // firmante real que no declare uno distinto para la Reference).
    let reference_canonicalization_algorithm = signature_node
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "Transform")
        .filter_map(|n| n.attribute("Algorithm"))
        .find(|alg| is_canonicalization_algorithm(alg))
        .map(|s| s.to_string())
        .unwrap_or_else(|| canonicalization_algorithm.clone());

    // Transformada enveloped-signature: el digest de la Reference URI=""
    // se calculo sobre el documento SIN el propio <ds:Signature>. Se
    // reconstruye quitandolo del XML (texto, no DOM) y reparseando --
    // igual de valido que operar sobre el arbol.
    let signature_xml_slice = &signed_xml[signature_node.range()];
    let without_signature = signed_xml.replacen(signature_xml_slice, "", 1);
    let unsigned_doc =
        roxmltree::Document::parse(&without_signature).map_err(|e| SignError::Xml(e.to_string()))?;
    let canonical_doc =
        canonicalize_by_algorithm(&reference_canonicalization_algorithm, unsigned_doc.root_element())?;
    let recomputed_digest = STANDARD.encode(digest_bytes(&digest_algorithm, canonical_doc.as_bytes())?);

    if recomputed_digest != digest_value {
        return Ok(false);
    }

    // SignedInfo se canonicaliza DENTRO del documento ya firmado (mismo
    // contexto de namespaces en-scope que uso `sign_ubl` al firmar), no
    // aislado.
    let signed_info_node = signature_node
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "SignedInfo")
        .ok_or_else(|| SignError::Verify("no se encontro ds:SignedInfo".into()))?;
    let canonical_signed_info = canonicalize_by_algorithm(&canonicalization_algorithm, signed_info_node)?;
    let signed_info_digest_algorithm = digest_algorithm_for_signature(&signature_algorithm)?;
    let signed_info_digest = digest_bytes(signed_info_digest_algorithm, canonical_signed_info.as_bytes())?;

    let certificate_der = STANDARD
        .decode(&certificate_der_base64)
        .map_err(|e| SignError::Verify(format!("ds:X509Certificate no es base64 valido: {e}")))?;
    let (_, certificate) = x509_parser::parse_x509_certificate(&certificate_der)
        .map_err(|e| SignError::Verify(format!("certificado X.509 invalido: {e}")))?;
    // El contenido del BIT STRING de SubjectPublicKeyInfo para una llave
    // RSA es directamente el RSAPublicKey en PKCS#1 (no un SPKI anidado
    // de nuevo), por eso se decodifica con `from_pkcs1_der`, no
    // `from_public_key_der`.
    let public_key = RsaPublicKey::from_pkcs1_der(certificate.public_key().subject_public_key.data.as_ref())
        .map_err(|e| SignError::Verify(format!("llave publica RSA invalida en el certificado: {e}")))?;

    let signature_bytes = STANDARD
        .decode(&signature_value_base64)
        .map_err(|e| SignError::Verify(format!("ds:SignatureValue no es base64 valido: {e}")))?;

    verify_rsa(&signature_algorithm, &public_key, &signed_info_digest, &signature_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un CDR real de SUNAT no firma con el mismo metodo que esta libreria
    /// usa para firmar (SHA-1/RSA-SHA1/C14N inclusivo): usa
    /// SHA-256/RSA-SHA256 y C14N exclusivo con comentarios. Esta prueba
    /// arma a mano una firma con esa combinacion (sin pasar por
    /// `sign_ubl`, que solo sabe firmar con el metodo de la referencia PHP)
    /// para confirmar que `verify_signed_xml` la acepta igual, leyendo los
    /// algoritmos que el propio documento declara.
    #[test]
    fn verify_signed_xml_accepts_sha256_and_exclusive_c14n_with_comments() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
        let cert_pem = std::fs::read_to_string(format!("{dir}/cert.pem")).unwrap();
        let key_pem = std::fs::read_to_string(format!("{dir}/key.pem")).unwrap();
        let cert_der_base64: String = cert_pem.lines().filter(|l| !l.starts_with("-----")).collect();
        let private_key = RsaPrivateKey::from_pkcs8_pem(&key_pem).unwrap();

        let unsigned = r#"<?xml version="1.0" encoding="UTF-8"?>
<ApplicationResponse xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2" xmlns:ext="urn:oasis:names:specification:ubl:schema:xsd:CommonExtensionComponents-2">
<ext:UBLExtensions><ext:UBLExtension><ext:ExtensionContent></ext:ExtensionContent></ext:UBLExtension></ext:UBLExtensions>
<cbc:ID>R-F001-1</cbc:ID>
</ApplicationResponse>
"#;

        let doc = roxmltree::Document::parse(unsigned).unwrap();
        let canonical_doc = canonicalize_exclusive(doc.root_element(), true);
        let digest_value = STANDARD.encode(Sha256::digest(canonical_doc.as_bytes()));

        let unsigned_signature_xml = format!(
            "<ds:Signature xmlns:ds=\"http://www.w3.org/2000/09/xmldsig#\" Id=\"CDR-SIGN\">\
<ds:SignedInfo>\
<ds:CanonicalizationMethod Algorithm=\"{EXC_C14N_WITH_COMMENTS}\"/>\
<ds:SignatureMethod Algorithm=\"{SIGNATURE_RSA_SHA256}\"/>\
<ds:Reference URI=\"\">\
<ds:Transforms><ds:Transform Algorithm=\"http://www.w3.org/2000/09/xmldsig#enveloped-signature\"/>\
<ds:Transform Algorithm=\"{EXC_C14N_WITH_COMMENTS}\"/></ds:Transforms>\
<ds:DigestMethod Algorithm=\"{DIGEST_SHA256}\"/>\
<ds:DigestValue>{digest_value}</ds:DigestValue>\
</ds:Reference>\
</ds:SignedInfo>\
<ds:SignatureValue></ds:SignatureValue>\
<ds:KeyInfo><ds:X509Data><ds:X509Certificate>{cert_der_base64}</ds:X509Certificate></ds:X509Data></ds:KeyInfo>\
</ds:Signature>"
        );

        let intermediate_xml =
            insert_into_empty_extension_content(unsigned, &unsigned_signature_xml).unwrap();
        let intermediate_doc = roxmltree::Document::parse(&intermediate_xml).unwrap();
        let signed_info_node = intermediate_doc
            .descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "SignedInfo")
            .unwrap();
        let canonical_signed_info = canonicalize_exclusive(signed_info_node, true);
        let signed_info_digest = Sha256::digest(canonical_signed_info.as_bytes());
        let signature_bytes = private_key
            .sign(Pkcs1v15Sign::new::<Sha256>(), &signed_info_digest)
            .unwrap();
        let signature_value = STANDARD.encode(signature_bytes);

        let final_signature_xml = unsigned_signature_xml.replace(
            "<ds:SignatureValue></ds:SignatureValue>",
            &format!("<ds:SignatureValue>{signature_value}</ds:SignatureValue>"),
        );
        let signed = insert_into_empty_extension_content(unsigned, &final_signature_xml).unwrap();

        assert_eq!(verify_signed_xml(&signed).unwrap(), true);
    }

    /// `tests/fixtures/cert.pfx` es un PKCS12 sintetico generado para esta
    /// prueba (`openssl pkcs12 -export`) a partir del mismo par cert/key de
    /// `tests/fixtures/{cert,key}.pem` que ya usa `compat_reference.rs` --
    /// no es un certificado real de SUNAT, solo prueba que la extraccion
    /// del .pfx reproduce exactamente el mismo cert/key que el par PEM ya
    /// validado contra la referencia PHP.
    #[test]
    fn load_pfx_matches_the_reference_pem_pair() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
        let pfx_bytes = std::fs::read(format!("{dir}/cert.pfx")).unwrap();
        let cert_pem = std::fs::read_to_string(format!("{dir}/cert.pem")).unwrap();

        let (cert_der_base64, private_key_pem) = load_pfx(&pfx_bytes, "test1234").unwrap();

        let expected_cert_der_base64: String =
            cert_pem.lines().filter(|l| !l.starts_with("-----")).collect();
        assert_eq!(cert_der_base64, expected_cert_der_base64);

        // La llave extraida debe ser una PEM PKCS8 valida y utilizable:
        // si el DER decodificado del .pfx no fuera realmente PKCS8, esto
        // fallaria al parsear.
        RsaPrivateKey::from_pkcs8_pem(&private_key_pem).expect("la llave extraida del .pfx debe ser PKCS8 valido");
    }

    /// `tests/fixtures/cert_aes.pfx` es el mismo par cert/key, pero
    /// exportado con el esquema PBES2 + AES-256-CBC (`openssl pkcs12
    /// -export -certpbe AES-256-CBC -keypbe AES-256-CBC -macalg sha256`)
    /// -- el que usa OpenSSL 3 por defecto al exportar un .pfx hoy en dia.
    /// `cert.pfx` (la otra prueba) usa el esquema legacy (3DES/RC2): un
    /// crate que solo entienda ese legacy fallaria con este archivo.
    #[test]
    fn load_pfx_handles_the_modern_pbes2_aes_scheme() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
        let pfx_bytes = std::fs::read(format!("{dir}/cert_aes.pfx")).unwrap();
        let cert_pem = std::fs::read_to_string(format!("{dir}/cert.pem")).unwrap();

        let (cert_der_base64, private_key_pem) = load_pfx(&pfx_bytes, "test1234").unwrap();

        let expected_cert_der_base64: String =
            cert_pem.lines().filter(|l| !l.starts_with("-----")).collect();
        assert_eq!(cert_der_base64, expected_cert_der_base64);
        RsaPrivateKey::from_pkcs8_pem(&private_key_pem).expect("la llave extraida del .pfx debe ser PKCS8 valido");
    }

    #[test]
    fn load_pfx_rejects_a_wrong_password() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
        let pfx_bytes = std::fs::read(format!("{dir}/cert.pfx")).unwrap();
        assert!(load_pfx(&pfx_bytes, "contrasena-incorrecta").is_err());
    }

    fn sign_with_fixtures(unsigned_xml: &str) -> String {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
        let cert_pem = std::fs::read_to_string(format!("{dir}/cert.pem")).unwrap();
        let key_pem = std::fs::read_to_string(format!("{dir}/key.pem")).unwrap();
        let cert_der_base64: String = cert_pem.lines().filter(|l| !l.starts_with("-----")).collect();
        sign_ubl(unsigned_xml, &cert_der_base64, &key_pem).unwrap()
    }

    #[test]
    fn verify_signed_xml_accepts_a_signature_it_just_produced() {
        let unsigned = r#"<?xml version="1.0" encoding="UTF-8"?>
<Invoice xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2" xmlns:ext="urn:oasis:names:specification:ubl:schema:xsd:CommonExtensionComponents-2">
<ext:UBLExtensions><ext:UBLExtension><ext:ExtensionContent></ext:ExtensionContent></ext:UBLExtension></ext:UBLExtensions>
<cbc:ID>F001-1</cbc:ID>
</Invoice>
"#;
        let signed = sign_with_fixtures(unsigned);
        assert_eq!(verify_signed_xml(&signed).unwrap(), true);
    }

    #[test]
    fn verify_signed_xml_rejects_a_tampered_signature_value() {
        let unsigned = r#"<?xml version="1.0" encoding="UTF-8"?>
<Invoice xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2" xmlns:ext="urn:oasis:names:specification:ubl:schema:xsd:CommonExtensionComponents-2">
<ext:UBLExtensions><ext:UBLExtension><ext:ExtensionContent></ext:ExtensionContent></ext:UBLExtension></ext:UBLExtensions>
<cbc:ID>F001-1</cbc:ID>
</Invoice>
"#;
        let signed = sign_with_fixtures(unsigned);
        // Cambia un caracter del SignatureValue (siempre base64, "A" es
        // un caracter base64 valido en cualquier posicion de ese alfabeto,
        // asi que el XML sigue siendo parseable, solo la firma queda mal).
        let tampered = {
            let start = signed.find("<ds:SignatureValue>").unwrap() + "<ds:SignatureValue>".len();
            let mut bytes = signed.into_bytes();
            bytes[start] = if bytes[start] == b'A' { b'B' } else { b'A' };
            String::from_utf8(bytes).unwrap()
        };
        assert_eq!(verify_signed_xml(&tampered).unwrap(), false);
    }

    #[test]
    fn verify_signed_xml_rejects_a_tampered_document() {
        let unsigned = r#"<?xml version="1.0" encoding="UTF-8"?>
<Invoice xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2" xmlns:ext="urn:oasis:names:specification:ubl:schema:xsd:CommonExtensionComponents-2">
<ext:UBLExtensions><ext:UBLExtension><ext:ExtensionContent></ext:ExtensionContent></ext:UBLExtension></ext:UBLExtensions>
<cbc:ID>F001-1</cbc:ID>
</Invoice>
"#;
        let signed = sign_with_fixtures(unsigned);
        let tampered = signed.replace("F001-1", "F001-2");
        assert_eq!(verify_signed_xml(&tampered).unwrap(), false);
    }
}

fn build_signature_xml(digest_value: &str, signature_value: &str, certificate_der_base64: &str) -> String {
    format!(
        "<ds:Signature xmlns:ds=\"http://www.w3.org/2000/09/xmldsig#\" Id=\"{id}\">\
<ds:SignedInfo>\
<ds:CanonicalizationMethod Algorithm=\"http://www.w3.org/TR/2001/REC-xml-c14n-20010315\"/>\
<ds:SignatureMethod Algorithm=\"http://www.w3.org/2000/09/xmldsig#rsa-sha1\"/>\
<ds:Reference URI=\"\">\
<ds:Transforms><ds:Transform Algorithm=\"http://www.w3.org/2000/09/xmldsig#enveloped-signature\"/></ds:Transforms>\
<ds:DigestMethod Algorithm=\"http://www.w3.org/2000/09/xmldsig#sha1\"/>\
<ds:DigestValue>{digest_value}</ds:DigestValue>\
</ds:Reference>\
</ds:SignedInfo>\
<ds:SignatureValue>{signature_value}</ds:SignatureValue>\
<ds:KeyInfo><ds:X509Data><ds:X509Certificate>{cert}</ds:X509Certificate></ds:X509Data></ds:KeyInfo>\
</ds:Signature>",
        id = SIGNATURE_ID,
        digest_value = digest_value,
        signature_value = signature_value,
        cert = certificate_der_base64,
    )
}

fn insert_into_empty_extension_content(xml: &str, signature_xml: &str) -> Result<String, SignError> {
    let placeholder = format!("{EXT_CONTENT_PLACEHOLDER_OPEN}{EXT_CONTENT_PLACEHOLDER_CLOSE}");
    if let Some(pos) = xml.find(&placeholder) {
        let mut out = String::with_capacity(xml.len() + signature_xml.len());
        out.push_str(&xml[..pos]);
        out.push_str(EXT_CONTENT_PLACEHOLDER_OPEN);
        out.push_str(signature_xml);
        out.push_str(EXT_CONTENT_PLACEHOLDER_CLOSE);
        out.push_str(&xml[pos + placeholder.len()..]);
        return Ok(out);
    }
    Err(SignError::NoEmptyExtensionContent)
}
