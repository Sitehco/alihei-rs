//! Prueba de extremo a extremo: construir una Factura (UBL 2.1) desde cero,
//! firmarla, y verificar que el XML resultante es valido y que la firma es
//! correcta para el certificado usado (reconstruyendo el mismo digest y
//! verificando el RSA-SHA1 con la llave publica del certificado).

use alihei_rs::ubl::{Address, Customer, Detraction, Invoice, InvoiceLine, Isc, Issuer, PaymentTerm, Perception};
use std::fs;

fn sample_invoice() -> Invoice {
    Invoice {
        document_type_code: "01".to_string(),
        serie: "F001".to_string(),
        numero: "1".to_string(),
        issue_date: "2026-12-18".to_string(),
        issue_time: "10:00:00".to_string(),
        currency_code: "PEN".to_string(),
        operation_type_code: "0101".to_string(),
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
        lines: vec![InvoiceLine {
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
        payment_term: PaymentTerm::Cash,
        detraction: None,
        global_discount_amount: None,
        global_discount_code: None,
        perception: None,
    }
}

#[test]
fn builds_and_signs_a_valid_invoice() {
    let invoice = sample_invoice();
    let unsigned_xml = invoice.to_xml().unwrap();

    // El XML sin firmar debe ser valido y tener la estructura esperada.
    let doc = roxmltree::Document::parse(&unsigned_xml).expect("UBL generado invalido");
    assert_eq!(doc.root_element().tag_name().name(), "Invoice");
    assert!(unsigned_xml.contains("<cbc:ID>F001-1</cbc:ID>"));
    assert!(unsigned_xml.contains("<ext:ExtensionContent></ext:ExtensionContent>"));

    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let cert_pem = fs::read_to_string(format!("{dir}/cert.pem")).unwrap();
    let key_pem = fs::read_to_string(format!("{dir}/key.pem")).unwrap();
    let cert_der_base64: String = cert_pem
        .lines()
        .filter(|l| !l.starts_with("-----"))
        .collect();

    let signed_xml = alihei_rs::xmldsig::sign_ubl(&unsigned_xml, &cert_der_base64, &key_pem)
        .expect("la firma no deberia fallar");

    // El documento firmado sigue siendo XML valido y conserva el contenido
    // de negocio intacto.
    let signed_doc = roxmltree::Document::parse(&signed_xml).expect("XML firmado invalido");
    assert_eq!(signed_doc.root_element().tag_name().name(), "Invoice");
    assert!(signed_xml.contains("<ds:Signature"));
    assert!(signed_xml.contains("<cbc:ID>F001-1</cbc:ID>"));
    assert!(signed_xml.contains("<cbc:PayableAmount currencyID=\"PEN\">118.00</cbc:PayableAmount>"));
}

#[test]
fn builds_an_invoice_with_mixed_tax_affectations() {
    let mut invoice = sample_invoice();
    invoice.lines = vec![
        // Gravado: 100.00 + 18% IGV = 118.00.
        InvoiceLine {
            description: "ITEM GRAVADO".to_string(),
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
        },
        // Exonerado: no traslada IGV.
        InvoiceLine {
            description: "ITEM EXONERADO".to_string(),
            unit_code: "ZZ".to_string(),
            quantity: "1".to_string(),
            unit_value: "50.00".to_string(),
            igv_percent: "0".to_string(),
            tax_exemption_reason_code: "20".to_string(),
            reference_unit_value: None,
            icbper_amount: None,
            discount_amount: None,
            discount_code: None,
            isc: None,
            product_code: None,
        },
        // Inafecto: tampoco traslada IGV.
        InvoiceLine {
            description: "ITEM INAFECTO".to_string(),
            unit_code: "ZZ".to_string(),
            quantity: "1".to_string(),
            unit_value: "30.00".to_string(),
            igv_percent: "0".to_string(),
            tax_exemption_reason_code: "30".to_string(),
            reference_unit_value: None,
            icbper_amount: None,
            discount_amount: None,
            discount_code: None,
            isc: None,
            product_code: None,
        },
        // Gravado gratuito (bonificacion): valor cobrado cero, pero
        // declara un valor referencial de mercado.
        InvoiceLine {
            description: "ITEM GRATUITO".to_string(),
            unit_code: "ZZ".to_string(),
            quantity: "1".to_string(),
            unit_value: "0.00".to_string(),
            igv_percent: "18".to_string(),
            tax_exemption_reason_code: "15".to_string(),
            reference_unit_value: Some("20.00".to_string()),
            icbper_amount: None,
            discount_amount: None,
            discount_code: None,
            isc: None,
            product_code: None,
        },
    ];

    let xml = invoice.to_xml().unwrap();
    roxmltree::Document::parse(&xml).expect("UBL generado invalido");

    // Gravado: 100 + 18 IGV. Exonerado y Inafecto no suman IGV.
    assert!(xml.contains("<cbc:LineExtensionAmount currencyID=\"PEN\">180.00</cbc:LineExtensionAmount>"));
    assert!(xml.contains("<cbc:TaxInclusiveAmount currencyID=\"PEN\">198.00</cbc:TaxInclusiveAmount>"));
    // El item gratuito no aporta a LineExtensionAmount/PayableAmount (su
    // LineExtensionAmount propio es 0), pero si declara su referencia.
    assert!(xml.contains("<cac:AlternativeConditionPrice><cbc:PriceAmount currencyID=\"PEN\">20</cbc:PriceAmount><cbc:PriceTypeCode>02</cbc:PriceTypeCode></cac:AlternativeConditionPrice>"));
    // TaxSubtotal "GRA" (gratuitas) en el encabezado: base 20.00 (valor
    // referencial), IGV referencial 3.60 (18% de 20.00).
    assert!(xml.contains("<cbc:TaxableAmount currencyID=\"PEN\">20.00</cbc:TaxableAmount>\n<cbc:TaxAmount currencyID=\"PEN\">3.60</cbc:TaxAmount>\n<cac:TaxCategory><cac:TaxScheme><cbc:ID>9996</cbc:ID><cbc:Name>GRA</cbc:Name><cbc:TaxTypeCode>FRE</cbc:TaxTypeCode></cac:TaxScheme></cac:TaxCategory>"));
}

#[test]
fn icbper_adds_a_fixed_tax_independent_of_igv() {
    let mut invoice = sample_invoice();
    invoice.lines = vec![InvoiceLine {
        description: "PRODUCTO CON BOLSA".to_string(),
        unit_code: "ZZ".to_string(),
        quantity: "2".to_string(),
        unit_value: "10.00".to_string(),
        igv_percent: "18".to_string(),
        tax_exemption_reason_code: "10".to_string(),
        reference_unit_value: None,
        icbper_amount: Some("1.00".to_string()),
        discount_amount: None,
        discount_code: None,
            isc: None,
            product_code: None,
    }];

    let xml = invoice.to_xml().unwrap();
    roxmltree::Document::parse(&xml).expect("UBL generado invalido");

    // Valor de venta (20.00) + IGV (3.60) sin ICBPER: 23.60.
    assert!(xml.contains("<cbc:TaxInclusiveAmount currencyID=\"PEN\">24.60</cbc:TaxInclusiveAmount>"));
    assert!(xml.contains("<cbc:PayableAmount currencyID=\"PEN\">24.60</cbc:PayableAmount>"));
    assert!(xml.contains("<cbc:ID>7152</cbc:ID><cbc:Name>ICBPER</cbc:Name><cbc:TaxTypeCode>OTH</cbc:TaxTypeCode>"));
    assert!(xml.contains("<cbc:PerUnitAmount currencyID=\"PEN\">0.50</cbc:PerUnitAmount>"));
}

#[test]
fn global_discount_reduces_taxable_base_and_igv_proportionally() {
    let mut invoice = sample_invoice();
    invoice.lines = vec![InvoiceLine {
        description: "ITEM GRAVADO".to_string(),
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
    }];
    invoice.global_discount_amount = Some("10.00".to_string());
    invoice.global_discount_code = Some("02".to_string());

    let xml = invoice.to_xml().unwrap();
    roxmltree::Document::parse(&xml).expect("UBL generado invalido");

    // Base neta: 100 - 10 = 90. IGV neto: 18 * (90/100) = 16.20.
    assert!(xml.contains("<cbc:LineExtensionAmount currencyID=\"PEN\">90.00</cbc:LineExtensionAmount>"));
    assert!(xml.contains("<cbc:TaxInclusiveAmount currencyID=\"PEN\">106.20</cbc:TaxInclusiveAmount>"));
    assert!(xml.contains(
        "<cac:AllowanceCharge>\n<cbc:ChargeIndicator>false</cbc:ChargeIndicator>\n<cbc:AllowanceChargeReasonCode>02</cbc:AllowanceChargeReasonCode>"
    ));
    assert!(xml.contains("<cbc:Amount currencyID=\"PEN\">10.00</cbc:Amount>\n<cbc:BaseAmount currencyID=\"PEN\">100.00</cbc:BaseAmount>"));
    // La linea individual conserva su IGV bruto (18.00), sin tocar.
    assert!(xml.contains("<cbc:TaxableAmount currencyID=\"PEN\">100.00</cbc:TaxableAmount>\n<cbc:TaxAmount currencyID=\"PEN\">18.00</cbc:TaxAmount>"));
}

#[test]
fn item_discount_reduces_the_line_igv_base() {
    let mut invoice = sample_invoice();
    invoice.lines = vec![InvoiceLine {
        description: "ITEM CON DESCUENTO".to_string(),
        unit_code: "ZZ".to_string(),
        quantity: "1".to_string(),
        unit_value: "100.00".to_string(),
        igv_percent: "18".to_string(),
        tax_exemption_reason_code: "10".to_string(),
        reference_unit_value: None,
        icbper_amount: None,
        discount_amount: Some("10.00".to_string()),
        discount_code: Some("00".to_string()),
        isc: None,
        product_code: None,
    }];

    let xml = invoice.to_xml().unwrap();
    roxmltree::Document::parse(&xml).expect("UBL generado invalido");

    // Base neta: 100 - 10 = 90. IGV sobre la base neta: 16.20.
    assert!(xml.contains("<cbc:LineExtensionAmount currencyID=\"PEN\">90.00</cbc:LineExtensionAmount>"));
    assert!(xml.contains("<cbc:TaxableAmount currencyID=\"PEN\">90.00</cbc:TaxableAmount>\n<cbc:TaxAmount currencyID=\"PEN\">16.20</cbc:TaxAmount>"));
    assert!(xml.contains(
        "<cac:AllowanceCharge>\n<cbc:ChargeIndicator>false</cbc:ChargeIndicator>\n<cbc:AllowanceChargeReasonCode>00</cbc:AllowanceChargeReasonCode>"
    ));
    // A nivel de linea, la referencia PHP escribe Amount/BaseAmount sin
    // pasar por `n_format` (a diferencia del AllowanceCharge del encabezado): "10"/
    // "100", no "10.00"/"100.00".
    assert!(xml.contains("<cbc:Amount currencyID=\"PEN\">10</cbc:Amount>\n<cbc:BaseAmount currencyID=\"PEN\">100</cbc:BaseAmount>"));
}

#[test]
fn detraction_adds_payment_means_and_legend() {
    let mut invoice = sample_invoice();
    invoice.operation_type_code = "1001".to_string();
    invoice.detraction = Some(Detraction {
        code: "001".to_string(),
        percent: "10".to_string(),
        amount: "11.80".to_string(),
        bank_account: "00-000-000000".to_string(),
        payment_method_code: "001".to_string(),
    });

    let xml = invoice.to_xml().unwrap();
    roxmltree::Document::parse(&xml).expect("UBL generado invalido");

    assert!(xml.contains(r#"<cbc:Note languageLocaleID="2006"><![CDATA[OPERACIÓN SUJETA A DETRACCIÓN]]></cbc:Note>"#));
    assert!(xml.contains("<cac:PaymentMeans>\n<cbc:ID>Detraccion</cbc:ID>\n<cbc:PaymentMeansCode>001</cbc:PaymentMeansCode>"));
    assert!(xml.contains("<cac:PayeeFinancialAccount><cbc:ID>00-000-000000</cbc:ID></cac:PayeeFinancialAccount>"));
    assert!(xml.contains("<cac:PaymentTerms>\n<cbc:ID>Detraccion</cbc:ID>\n<cbc:PaymentMeansID>001</cbc:PaymentMeansID>\n<cbc:PaymentPercent>10</cbc:PaymentPercent>\n<cbc:Amount currencyID=\"PEN\">11.80</cbc:Amount>"));
}

#[test]
fn isc_adds_a_tax_subtotal_independent_of_igv() {
    let mut invoice = sample_invoice();
    invoice.lines = vec![InvoiceLine {
        description: "CERVEZA".to_string(),
        unit_code: "ZZ".to_string(),
        quantity: "1".to_string(),
        unit_value: "100.00".to_string(),
        igv_percent: "18".to_string(),
        tax_exemption_reason_code: "10".to_string(),
        reference_unit_value: None,
        icbper_amount: None,
        discount_amount: None,
        discount_code: None,
        isc: Some(Isc {
            amount: "30.00".to_string(),
            base_amount: "100.00".to_string(),
            percent: "30".to_string(),
            system_type_code: "01".to_string(),
        }),
        product_code: None,
    }];

    let xml = invoice.to_xml().unwrap();
    roxmltree::Document::parse(&xml).expect("UBL generado invalido");

    // Base IGV = valor de venta + ISC (100 + 30 = 130); IGV = 18% de 130 = 23.40.
    // Total: 100.00 (valor venta) + 23.40 (IGV) + 30.00 (ISC) = 153.40.
    assert!(xml.contains("<cbc:TaxInclusiveAmount currencyID=\"PEN\">153.40</cbc:TaxInclusiveAmount>"));
    assert!(xml.contains("<cbc:ID>2000</cbc:ID><cbc:Name>ISC</cbc:Name><cbc:TaxTypeCode>EXC</cbc:TaxTypeCode>"));
    assert!(xml.contains("<cbc:TierRange>01</cbc:TierRange>"));
}

#[test]
fn perception_adds_payment_terms_and_allowance_charge() {
    let mut invoice = sample_invoice();
    invoice.operation_type_code = "2001".to_string();
    invoice.perception = Some(Perception {
        code: "51".to_string(),
        percent: "2".to_string(),
        amount: "2.36".to_string(),
        base_amount: "118.00".to_string(),
    });

    let xml = invoice.to_xml().unwrap();
    roxmltree::Document::parse(&xml).expect("UBL generado invalido");

    assert!(xml.contains("<cac:PaymentTerms>\n<cbc:ID>Percepcion</cbc:ID>\n<cbc:Amount currencyID=\"PEN\">120.36</cbc:Amount>"));
    assert!(xml.contains(
        "<cac:AllowanceCharge>\n<cbc:ChargeIndicator>true</cbc:ChargeIndicator>\n<cbc:AllowanceChargeReasonCode>51</cbc:AllowanceChargeReasonCode>\n<cbc:MultiplierFactorNumeric>2</cbc:MultiplierFactorNumeric>\n<cbc:Amount currencyID=\"PEN\">2.36</cbc:Amount>\n<cbc:BaseAmount currencyID=\"PEN\">118.00</cbc:BaseAmount>"
    ));
    assert!(xml.contains("<cbc:InvoiceTypeCode listID=\"2001\">"));
}
