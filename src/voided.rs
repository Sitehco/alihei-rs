//! Comunicacion de Baja (misma plantilla que usa la referencia PHP): anula uno o mas
//! comprobantes ya emitidos y aceptados (Factura/Boleta/Nota), de forma
//! asincrona via `sendSummary` -- mismo contrato SOAP que
//! `crate::summary::Summary`, SUNAT distingue uno de otro por el contenido
//! del XML (`VoidedDocuments` vs `SummaryDocuments`), no por la operacion.

use crate::ubl::{esc, Issuer};
use std::fmt::Write as _;

pub struct VoidedDetail {
    /// "01" Factura, "03" Boleta, "07" Nota de Credito, "08" Nota de Debito.
    pub document_type_code: String,
    pub series: String,
    pub correlativo: String,
    pub reason: String,
}

pub struct Voided {
    pub correlativo: String,
    /// Fecha de emision de los comprobantes que se anulan (`YYYY-MM-DD`).
    pub generation_date: String,
    /// Fecha de esta comunicacion de baja (`YYYY-MM-DD`).
    pub communication_date: String,
    pub issuer: Issuer,
    pub details: Vec<VoidedDetail>,
}

impl Voided {
    /// `RA-{fecha comunicacion sin guiones}-{correlativo}`.
    pub fn xml_id(&self) -> String {
        format!("RA-{}-{}", self.communication_date.replace('-', ""), self.correlativo)
    }

    /// `{ruc}-{xml_id}`: nombre de archivo sin extension para `sendSummary`.
    pub fn file_stem(&self) -> String {
        format!("{}-{}", self.issuer.ruc, self.xml_id())
    }

    /// Serializa a UBL `<VoidedDocuments>`, con un
    /// `<ext:ExtensionContent></ext:ExtensionContent>` vacio listo para
    /// `crate::xmldsig::sign_ubl`.
    pub fn to_xml(&self) -> String {
        let mut out = String::new();
        let _ = write!(
            out,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<VoidedDocuments xmlns="urn:sunat:names:specification:ubl:peru:schema:xsd:VoidedDocuments-1" xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2" xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2" xmlns:ext="urn:oasis:names:specification:ubl:schema:xsd:CommonExtensionComponents-2" xmlns:sac="urn:sunat:names:specification:ubl:peru:schema:xsd:SunatAggregateComponents-1">
<ext:UBLExtensions><ext:UBLExtension><ext:ExtensionContent></ext:ExtensionContent></ext:UBLExtension></ext:UBLExtensions>
<cbc:UBLVersionID>2.0</cbc:UBLVersionID>
<cbc:CustomizationID>1.0</cbc:CustomizationID>
<cbc:ID>{xml_id}</cbc:ID>
<cbc:ReferenceDate>{generation_date}</cbc:ReferenceDate>
<cbc:IssueDate>{communication_date}</cbc:IssueDate>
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
            communication_date = esc(&self.communication_date),
            ruc = esc(&self.issuer.ruc),
            // Dentro de CDATA el texto va tal cual (sin escapar): ver
            // comentario extenso en `crate::ubl::Invoice::to_xml`.
            razon_social = &self.issuer.razon_social,
        );

        for (i, det) in self.details.iter().enumerate() {
            let _ = write!(
                out,
                r#"<sac:VoidedDocumentsLine>
<cbc:LineID>{id}</cbc:LineID>
<cbc:DocumentTypeCode>{document_type_code}</cbc:DocumentTypeCode>
<sac:DocumentSerialID>{series}</sac:DocumentSerialID>
<sac:DocumentNumberID>{correlativo}</sac:DocumentNumberID>
<sac:VoidReasonDescription><![CDATA[{reason}]]></sac:VoidReasonDescription>
</sac:VoidedDocumentsLine>
"#,
                id = i + 1,
                document_type_code = esc(&det.document_type_code),
                series = esc(&det.series),
                correlativo = esc(&det.correlativo),
                // Dentro de CDATA el texto va tal cual (sin escapar).
                reason = &det.reason,
            );
        }

        out.push_str("</VoidedDocuments>\n");
        out
    }
}
