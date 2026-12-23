//! Resumen Diario de Boletas (misma plantilla que usa la referencia PHP):
//! comunica a SUNAT, de forma asincrona via `sendSummary`, las Boletas emitidas en un
//! dia (catalogo 19 de estado: "1" adicionado). Se envia comprimido como
//! Factura/Nota, pero la respuesta es un `ticket` (no un CDR inmediato):
//! el CDR real se obtiene despues con `crate::soap::get_status`.
//!
//! Alcance: una linea por Boleta, con sus totales por categoria IGV (igual
//! clasificacion que `crate::ubl::TaxAffectation`) y, opcionalmente, la
//! referencia a la Boleta que una Nota modifica. Sin percepcion, ISC,
//! IVAP, ICBPER ni otros tributos en el resumen (fuera de este alcance,
//! igual que en Factura/Nota, ver README).

use crate::ubl::{esc, money, validate_decimal, InvalidAmount, Issuer};
use std::fmt::Write as _;

pub struct SummaryDetail {
    /// "03" Boleta, "07" Nota de Credito, "08" Nota de Debito.
    pub document_type_code: String,
    /// `{serie}-{numero}` del comprobante que se reporta.
    pub series_number: String,
    pub customer_document_type_code: String,
    pub customer_document_number: String,
    /// Solo si este item es una Nota: `{serie}-{numero}` de la Boleta que
    /// modifica.
    pub reference_document: Option<String>,
    /// Catalogo 19: "1" adicionado (unico caso que esta libreria arma).
    pub status_code: String,
    pub total: String,
    /// Gravadas (catalogo 19 de categoria, `InstructionID` "01").
    pub taxable_amount: String,
    /// Exoneradas (`InstructionID` "02").
    pub exonerated_amount: String,
    /// Inafectas (`InstructionID` "03").
    pub unaffected_amount: String,
    pub igv_amount: String,
    pub igv_percent: String,
}

pub struct Summary {
    pub correlativo: String,
    /// Fecha de emision de los comprobantes que se reportan (`YYYY-MM-DD`).
    pub generation_date: String,
    /// Fecha de generacion de este resumen (`YYYY-MM-DD`).
    pub summary_date: String,
    pub currency_code: String,
    pub issuer: Issuer,
    pub details: Vec<SummaryDetail>,
}

impl Summary {
    /// `RC-{fecha resumen sin guiones}-{correlativo}`.
    pub fn xml_id(&self) -> String {
        format!("RC-{}-{}", self.summary_date.replace('-', ""), self.correlativo)
    }

    /// `{ruc}-{xml_id}`: nombre de archivo sin extension para `sendSummary`.
    pub fn file_stem(&self) -> String {
        format!("{}-{}", self.issuer.ruc, self.xml_id())
    }

    /// Serializa a UBL `<SummaryDocuments>`, con un
    /// `<ext:ExtensionContent></ext:ExtensionContent>` vacio listo para
    /// `crate::xmldsig::sign_ubl`. `Err(InvalidAmount)` si algun monto de
    /// `details` no es un decimal valido.
    pub fn to_xml(&self) -> Result<String, InvalidAmount> {
        for det in &self.details {
            validate_decimal("details[].total", &det.total)?;
            validate_decimal("details[].taxable_amount", &det.taxable_amount)?;
            validate_decimal("details[].exonerated_amount", &det.exonerated_amount)?;
            validate_decimal("details[].unaffected_amount", &det.unaffected_amount)?;
            validate_decimal("details[].igv_amount", &det.igv_amount)?;

            if !det.igv_percent.trim().is_empty() {
                validate_decimal("details[].igv_percent", &det.igv_percent)?;
            }
        }

        let mut out = String::new();
        let _ = write!(
            out,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<SummaryDocuments xmlns="urn:sunat:names:specification:ubl:peru:schema:xsd:SummaryDocuments-1" xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2" xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2" xmlns:ext="urn:oasis:names:specification:ubl:schema:xsd:CommonExtensionComponents-2" xmlns:sac="urn:sunat:names:specification:ubl:peru:schema:xsd:SunatAggregateComponents-1">
<ext:UBLExtensions><ext:UBLExtension><ext:ExtensionContent></ext:ExtensionContent></ext:UBLExtension></ext:UBLExtensions>
<cbc:UBLVersionID>2.0</cbc:UBLVersionID>
<cbc:CustomizationID>1.1</cbc:CustomizationID>
<cbc:ID>{xml_id}</cbc:ID>
<cbc:ReferenceDate>{generation_date}</cbc:ReferenceDate>
<cbc:IssueDate>{summary_date}</cbc:IssueDate>
<cac:Signature>
<cbc:ID>SIGN{ruc}</cbc:ID>
<cac:SignatoryParty>
<cac:PartyIdentification><cbc:ID>{ruc}</cbc:ID></cac:PartyIdentification>
<cac:PartyName><cbc:Name><![CDATA[{razon_social}]]></cbc:Name></cac:PartyName>
</cac:SignatoryParty>
<cac:DigitalSignatureAttachment><cac:ExternalReference><cbc:URI>#GREENTER-SIGN</cbc:URI></cac:ExternalReference></cac:DigitalSignatureAttachment>
</cac:Signature>
<cac:AccountingSupplierParty>
<cbc:CustomerAssignedAccountID>{ruc}</cbc:CustomerAssignedAccountID>
<cbc:AdditionalAccountID>6</cbc:AdditionalAccountID>
<cac:Party><cac:PartyLegalEntity><cbc:RegistrationName><![CDATA[{razon_social}]]></cbc:RegistrationName></cac:PartyLegalEntity></cac:Party>
</cac:AccountingSupplierParty>
"#,
            xml_id = esc(&self.xml_id()),
            generation_date = esc(&self.generation_date),
            summary_date = esc(&self.summary_date),
            ruc = esc(&self.issuer.ruc),
            // Dentro de CDATA el texto va tal cual (sin escapar): ver
            // comentario extenso en `crate::ubl::Invoice::to_xml`.
            razon_social = &self.issuer.razon_social,
        );

        for (i, det) in self.details.iter().enumerate() {
            let _ = write!(
                out,
                r#"<sac:SummaryDocumentsLine>
<cbc:LineID>{id}</cbc:LineID>
<cbc:DocumentTypeCode>{document_type_code}</cbc:DocumentTypeCode>
<cbc:ID>{series_number}</cbc:ID>
<cac:AccountingCustomerParty>
<cbc:CustomerAssignedAccountID>{cust_num_doc}</cbc:CustomerAssignedAccountID>
<cbc:AdditionalAccountID>{cust_tipo_doc}</cbc:AdditionalAccountID>
</cac:AccountingCustomerParty>
"#,
                id = i + 1,
                document_type_code = esc(&det.document_type_code),
                series_number = esc(&det.series_number),
                cust_num_doc = esc(&det.customer_document_number),
                cust_tipo_doc = esc(&det.customer_document_type_code),
            );
            if let Some(reference) = &det.reference_document {
                let _ = write!(
                    out,
                    r#"<cac:BillingReference><cac:InvoiceDocumentReference><cbc:ID>{reference}</cbc:ID><cbc:DocumentTypeCode>03</cbc:DocumentTypeCode></cac:InvoiceDocumentReference></cac:BillingReference>
"#,
                    reference = esc(reference),
                );
            }
            let _ = write!(
                out,
                r#"<cac:Status><cbc:ConditionCode>{status_code}</cbc:ConditionCode></cac:Status>
<sac:TotalAmount currencyID="{currency_code}">{total}</sac:TotalAmount>
"#,
                status_code = esc(&det.status_code),
                currency_code = esc(&self.currency_code),
                total = money_str(&det.total),
            );

            // Un `sac:BillingPayment` por categoria con monto distinto de
            // cero, en orden 01/02/03 -- confirmado contra el XML real de
            // la referencia PHP (tests/fixtures/daily_summary/xml en
            // apis-admin-rs): una categoria en 0.00 NUNCA se declara,
            // incluida Gravadas (01), aunque su plantilla la condicione a
            // "is not null" en vez de truthy como las demas -- en la
            // practica el resultado real es el mismo "se omite en cero"
            // para las 3.
            for (amount, instruction_id) in [
                (&det.taxable_amount, "01"),
                (&det.exonerated_amount, "02"),
                (&det.unaffected_amount, "03"),
            ] {
                let decimal: rust_decimal::Decimal = amount.parse().unwrap_or(rust_decimal::Decimal::ZERO);
                if decimal.is_zero() {
                    continue;
                }
                let _ = write!(
                    out,
                    r#"<sac:BillingPayment><cbc:PaidAmount currencyID="{currency_code}">{amount}</cbc:PaidAmount><cbc:InstructionID>{instruction_id}</cbc:InstructionID></sac:BillingPayment>
"#,
                    currency_code = esc(&self.currency_code),
                    amount = money(decimal),
                );
            }

            // `cbc:Percent` solo si `igv_percent` viene informado -- igual
            // que la plantilla de la referencia PHP (`det.porcentajeIgv is
            // not null`). SUNAT BETA rechaza el resumen con el error 2992 cuando falta
            // en un `TaxSubtotal` que declara IGV.
            let igv_percent = if det.igv_percent.trim().is_empty() {
                String::new()
            } else {
                format!(
                    "<cbc:Percent>{}</cbc:Percent>",
                    money_str(&det.igv_percent)
                )
            };

            let _ = write!(
                out,
                r#"<cac:TaxTotal>
<cbc:TaxAmount currencyID="{currency_code}">{igv_amount}</cbc:TaxAmount>
<cac:TaxSubtotal>
<cbc:TaxAmount currencyID="{currency_code}">{igv_amount}</cbc:TaxAmount>
<cac:TaxCategory>
{igv_percent}<cac:TaxScheme><cbc:ID>1000</cbc:ID><cbc:Name>IGV</cbc:Name><cbc:TaxTypeCode>VAT</cbc:TaxTypeCode></cac:TaxScheme>
</cac:TaxCategory>
</cac:TaxSubtotal>
</cac:TaxTotal>
</sac:SummaryDocumentsLine>
"#,
                currency_code = esc(&self.currency_code),
                igv_amount = money_str(&det.igv_amount),
            );
        }

        out.push_str("</SummaryDocuments>\n");
        Ok(out)
    }
}

fn money_str(s: &str) -> String {
    money(s.parse().unwrap_or(rust_decimal::Decimal::ZERO))
}
