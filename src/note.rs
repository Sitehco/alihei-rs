//! Generacion de UBL 2.1 para Nota de Credito (`CreditNote`, tipo "07") y
//! Nota de Debito (`DebitNote`, tipo "08"). Reutiliza integramente la
//! clasificacion tributaria de `crate::ubl` (catalogo SUNAT 07): la
//! aritmetica de una linea de nota es identica a la de una linea de
//! Factura/Boleta, solo cambia el documento que la envuelve.
//!
//! Replica el mapeador de Nota equivalente en apis.admin: motivo
//! (`reason_code`/`reason_description`, catalogo 09
//! para Nota de Credito, 10 para Nota de Debito) y la referencia al
//! comprobante que corrige (`reference_document_type_code` + serie-numero).

use crate::ubl::{
    esc, money, natural, natural_limited, Customer, InvalidAmount, InvoiceLine as NoteLine, Issuer, TaxAffectation,
};
use rust_decimal::Decimal;
use std::fmt::Write as _;

/// Misma estructura que una linea de Factura/Boleta (`crate::ubl::InvoiceLine`):
/// la aritmetica del catalogo SUNAT 07 no depende de que documento la
/// contenga.
pub use crate::ubl::InvoiceLine as Line;

/// "07" Nota de Credito, "08" Nota de Debito.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NoteKind {
    Credit,
    Debit,
}

impl NoteKind {
    fn root_tag(self) -> &'static str {
        match self {
            Self::Credit => "CreditNote",
            Self::Debit => "DebitNote",
        }
    }

    fn namespace(self) -> &'static str {
        match self {
            Self::Credit => "urn:oasis:names:specification:ubl:schema:xsd:CreditNote-2",
            Self::Debit => "urn:oasis:names:specification:ubl:schema:xsd:DebitNote-2",
        }
    }

    fn line_tag(self) -> &'static str {
        match self {
            Self::Credit => "CreditNoteLine",
            Self::Debit => "DebitNoteLine",
        }
    }

    fn quantity_tag(self) -> &'static str {
        match self {
            Self::Credit => "CreditedQuantity",
            Self::Debit => "DebitedQuantity",
        }
    }

    /// "07"/"08": mismo codigo que usa `doc.tipoDoc` para nombrar el .xml
    /// dentro del .zip (`{ruc}-{tipoDoc}-{serie}-{numero}`).
    pub fn document_type_code(self) -> &'static str {
        match self {
            Self::Credit => "07",
            Self::Debit => "08",
        }
    }
}

pub struct Note {
    pub kind: NoteKind,
    pub serie: String,
    pub numero: String,
    pub issue_date: String,
    pub issue_time: String,
    pub currency_code: String,
    /// Catalogo SUNAT 09 (Nota de Credito) o 10 (Nota de Debito).
    pub reason_code: String,
    pub reason_description: String,
    /// "01" factura, "03" boleta.
    pub reference_document_type_code: String,
    pub reference_document_series: String,
    pub reference_document_number: String,
    pub issuer: Issuer,
    pub customer: Customer,
    pub lines: Vec<NoteLine>,
}

struct HeaderTotals {
    gravado: Decimal,
    exonerado: Decimal,
    inafecto: Decimal,
    gratuitas: Decimal,
    igv: Decimal,
    igv_gratuitas: Decimal,
    icbper: Decimal,
    isc: Decimal,
    isc_base: Decimal,
}

impl Note {
    fn header_totals(&self) -> HeaderTotals {
        let mut t = HeaderTotals {
            gravado: Decimal::ZERO,
            exonerado: Decimal::ZERO,
            inafecto: Decimal::ZERO,
            gratuitas: Decimal::ZERO,
            igv: Decimal::ZERO,
            igv_gratuitas: Decimal::ZERO,
            icbper: Decimal::ZERO,
            isc: Decimal::ZERO,
            isc_base: Decimal::ZERO,
        };
        for line in &self.lines {
            t.icbper += line.icbper();
            t.isc += line.isc_amount();
            t.isc_base += line.isc.as_ref().map(|i| crate::ubl::parse_decimal(&i.base_amount)).unwrap_or(Decimal::ZERO);
            let affectation = line.affectation();
            if affectation.is_gratuitous() {
                t.gratuitas += line.reference_line_value();
                t.igv_gratuitas += line.reference_igv_amount();
                continue;
            }
            match affectation {
                TaxAffectation::Gravado => {
                    t.gravado += line.line_value();
                    t.igv += line.igv_amount();
                }
                TaxAffectation::Exonerado => t.exonerado += line.line_value(),
                TaxAffectation::Inafecto => t.inafecto += line.line_value(),
                _ => unreachable!("gratuitas ya se filtraron arriba"),
            }
        }
        t
    }

    /// Serializa la nota a UBL 2.1, con un `<ext:ExtensionContent></ext:ExtensionContent>`
    /// vacio listo para `crate::xmldsig::sign_ubl`. `Err(InvalidAmount)` si
    /// algun campo de monto/cantidad de alguna linea no es un decimal
    /// valido (ver `crate::ubl::InvoiceLine::validate_amounts`).
    pub fn to_xml(&self) -> Result<String, InvalidAmount> {
        for line in &self.lines {
            line.validate_amounts()?;
        }
        let totals = self.header_totals();
        let valor_venta = totals.gravado + totals.exonerado + totals.inafecto;
        let total_impuestos = totals.igv + totals.icbper + totals.isc;
        let total_venta = valor_venta + total_impuestos;

        let root_tag = self.kind.root_tag();
        let namespace = self.kind.namespace();
        let numero_afectado = format!(
            "{}-{}",
            esc(&self.reference_document_series),
            esc(&self.reference_document_number)
        );

        let mut out = String::new();
        let _ = write!(
            out,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<{root_tag} xmlns="{namespace}" xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2" xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2" xmlns:ext="urn:oasis:names:specification:ubl:schema:xsd:CommonExtensionComponents-2">
<ext:UBLExtensions><ext:UBLExtension><ext:ExtensionContent></ext:ExtensionContent></ext:UBLExtension></ext:UBLExtensions>
<cbc:UBLVersionID>2.1</cbc:UBLVersionID>
<cbc:CustomizationID>2.0</cbc:CustomizationID>
<cbc:ID>{serie}-{numero}</cbc:ID>
<cbc:IssueDate>{issue_date}</cbc:IssueDate>
<cbc:IssueTime>{issue_time}</cbc:IssueTime>
<cbc:DocumentCurrencyCode>{currency_code}</cbc:DocumentCurrencyCode>
<cac:DiscrepancyResponse>
<cbc:ReferenceID>{numero_afectado}</cbc:ReferenceID>
<cbc:ResponseCode>{reason_code}</cbc:ResponseCode>
<cbc:Description><![CDATA[{reason_description}]]></cbc:Description>
</cac:DiscrepancyResponse>
<cac:BillingReference>
<cac:InvoiceDocumentReference>
<cbc:ID>{numero_afectado}</cbc:ID>
<cbc:DocumentTypeCode>{reference_document_type_code}</cbc:DocumentTypeCode>
</cac:InvoiceDocumentReference>
</cac:BillingReference>
<cac:Signature>
<cbc:ID>SIGN{ruc}</cbc:ID>
<cac:SignatoryParty>
<cac:PartyIdentification><cbc:ID>{ruc}</cbc:ID></cac:PartyIdentification>
<cac:PartyName><cbc:Name><![CDATA[{razon_social}]]></cbc:Name></cac:PartyName>
</cac:SignatoryParty>
<cac:DigitalSignatureAttachment><cac:ExternalReference><cbc:URI>#GREENTER-SIGN</cbc:URI></cac:ExternalReference></cac:DigitalSignatureAttachment>
</cac:Signature>
<cac:AccountingSupplierParty>
<cac:Party>
<cac:PartyIdentification><cbc:ID schemeID="6">{ruc}</cbc:ID></cac:PartyIdentification>
"#,
            serie = esc(&self.serie),
            numero = esc(&self.numero),
            issue_date = esc(&self.issue_date),
            issue_time = esc(&self.issue_time),
            currency_code = esc(&self.currency_code),
            reason_code = esc(&self.reason_code),
            // Dentro de CDATA el texto va tal cual (sin escapar): ver
            // comentario extenso en `crate::ubl::Invoice::to_xml`.
            reason_description = &self.reason_description,
            reference_document_type_code = esc(&self.reference_document_type_code),
            ruc = esc(&self.issuer.ruc),
            razon_social = &self.issuer.razon_social,
        );

        // cac:PartyName (nombre comercial): igual que en ubl.rs, antes de
        // PartyLegalEntity y omitido si no hay nombre comercial.
        if let Some(commercial_name) = &self.issuer.commercial_name {
            let _ = writeln!(out, r#"<cac:PartyName><cbc:Name><![CDATA[{commercial_name}]]></cbc:Name></cac:PartyName>"#);
        }

        let _ = write!(
            out,
            r#"<cac:PartyLegalEntity>
<cbc:RegistrationName><![CDATA[{razon_social}]]></cbc:RegistrationName>
<cac:RegistrationAddress>
<cbc:ID>{ubigeo}</cbc:ID>
<cbc:AddressTypeCode>{cod_local}</cbc:AddressTypeCode>
<cbc:CityName>{provincia}</cbc:CityName>
<cbc:CountrySubentity>{departamento}</cbc:CountrySubentity>
<cbc:District>{distrito}</cbc:District>
<cac:AddressLine><cbc:Line><![CDATA[{direccion}]]></cbc:Line></cac:AddressLine>
<cac:Country><cbc:IdentificationCode>{codigo_pais}</cbc:IdentificationCode></cac:Country>
</cac:RegistrationAddress>
</cac:PartyLegalEntity>
"#,
            razon_social = &self.issuer.razon_social,
            ubigeo = esc(&self.issuer.address.ubigeo),
            cod_local = esc(&self.issuer.address.cod_local),
            provincia = esc(&self.issuer.address.provincia),
            departamento = esc(&self.issuer.address.departamento),
            distrito = esc(&self.issuer.address.distrito),
            direccion = &self.issuer.address.direccion,
            codigo_pais = esc(&self.issuer.address.codigo_pais),
        );

        // cac:Contact: solo si hay telefono o correo.
        if self.issuer.phone.is_some() || self.issuer.email.is_some() {
            out.push_str("<cac:Contact>\n");
            if let Some(phone) = &self.issuer.phone {
                let _ = writeln!(out, "<cbc:Telephone>{}</cbc:Telephone>", esc(phone));
            }
            if let Some(email) = &self.issuer.email {
                let _ = writeln!(out, "<cbc:ElectronicMail>{}</cbc:ElectronicMail>", esc(email));
            }
            out.push_str("</cac:Contact>\n");
        }

        let _ = write!(
            out,
            r#"</cac:Party>
</cac:AccountingSupplierParty>
<cac:AccountingCustomerParty>
<cac:Party>
<cac:PartyIdentification><cbc:ID schemeID="{cust_tipo_doc}">{cust_num_doc}</cbc:ID></cac:PartyIdentification>
<cac:PartyLegalEntity><cbc:RegistrationName><![CDATA[{cust_razon_social}]]></cbc:RegistrationName>
"#,
            cust_tipo_doc = esc(&self.customer.tipo_doc),
            cust_num_doc = esc(&self.customer.num_doc),
            cust_razon_social = &self.customer.razon_social,
        );

        if let Some(address) = &self.customer.address {
            out.push_str("<cac:RegistrationAddress>\n");
            if let Some(ubigeo) = &address.ubigeo {
                let _ = writeln!(out, "<cbc:ID>{}</cbc:ID>", esc(ubigeo));
            }
            let _ = writeln!(
                out,
                "<cac:AddressLine><cbc:Line><![CDATA[{}]]></cbc:Line></cac:AddressLine>\n<cac:Country><cbc:IdentificationCode>{}</cbc:IdentificationCode></cac:Country>",
                address.direccion,
                esc(&address.codigo_pais),
            );
            out.push_str("</cac:RegistrationAddress>\n");
        }

        out.push_str("</cac:PartyLegalEntity>\n</cac:Party>\n</cac:AccountingCustomerParty>\n");

        let _ = write!(
            out,
            r#"<cac:TaxTotal>
<cbc:TaxAmount currencyID="{currency_code}">{total_impuestos}</cbc:TaxAmount>
"#,
            currency_code = esc(&self.currency_code),
            total_impuestos = money(total_impuestos),
        );

        let currency_code = esc(&self.currency_code);
        // `tax` ya formateado: Inafecto/Exonerado declaran un "0" literal
        // (igual que en ubl.rs -- ver comentario ahi).
        let tax_subtotal = |taxable: Decimal, tax: &str, scheme_id: &str, scheme_name: &str, scheme_code: &str| {
            format!(
                r#"<cac:TaxSubtotal>
<cbc:TaxableAmount currencyID="{currency_code}">{taxable}</cbc:TaxableAmount>
<cbc:TaxAmount currencyID="{currency_code}">{tax}</cbc:TaxAmount>
<cac:TaxCategory><cac:TaxScheme><cbc:ID>{scheme_id}</cbc:ID><cbc:Name>{scheme_name}</cbc:Name><cbc:TaxTypeCode>{scheme_code}</cbc:TaxTypeCode></cac:TaxScheme></cac:TaxCategory>
</cac:TaxSubtotal>
"#,
                taxable = money(taxable),
            )
        };
        if !totals.isc.is_zero() {
            out.push_str(&tax_subtotal(totals.isc_base, &money(totals.isc), "2000", "ISC", "EXC"));
        }
        if !totals.gravado.is_zero() {
            out.push_str(&tax_subtotal(totals.gravado, &money(totals.igv), "1000", "IGV", "VAT"));
        }
        if !totals.inafecto.is_zero() {
            out.push_str(&tax_subtotal(totals.inafecto, "0", "9998", "INA", "FRE"));
        }
        if !totals.exonerado.is_zero() {
            out.push_str(&tax_subtotal(totals.exonerado, "0", "9997", "EXO", "VAT"));
        }
        if !totals.gratuitas.is_zero() {
            out.push_str(&tax_subtotal(totals.gratuitas, &money(totals.igv_gratuitas), "9996", "GRA", "FRE"));
        }
        if !totals.icbper.is_zero() {
            let _ = write!(
                out,
                r#"<cac:TaxSubtotal>
<cbc:TaxAmount currencyID="{currency_code}">{icbper}</cbc:TaxAmount>
<cac:TaxCategory><cac:TaxScheme><cbc:ID>7152</cbc:ID><cbc:Name>ICBPER</cbc:Name><cbc:TaxTypeCode>OTH</cbc:TaxTypeCode></cac:TaxScheme></cac:TaxCategory>
</cac:TaxSubtotal>
"#,
                icbper = money(totals.icbper),
            );
        }

        // A diferencia de Invoice, LegalMonetaryTotal de una Nota solo
        // declara PayableAmount (confirmado contra notacr2.1.xml.twig /
        // notadb2.1.xml.twig: no emiten LineExtensionAmount ni
        // TaxInclusiveAmount por defecto).
        let _ = write!(
            out,
            r#"</cac:TaxTotal>
<cac:LegalMonetaryTotal>
<cbc:PayableAmount currencyID="{currency_code}">{total_venta}</cbc:PayableAmount>
</cac:LegalMonetaryTotal>
"#,
            total_venta = money(total_venta),
        );

        let line_tag = self.kind.line_tag();
        let quantity_tag = self.kind.quantity_tag();

        for (i, line) in self.lines.iter().enumerate() {
            let affectation = line.affectation();
            let (scheme_id, scheme_name, scheme_code) =
                TaxAffectation::tax_scheme_for_code(&line.tax_exemption_reason_code);
            let igv_amount = line.igv_amount();

            let (line_value, tax_taxable_amount, tax_amount) = if affectation.is_gratuitous() {
                (line.reference_line_value(), line.reference_line_value(), line.reference_igv_amount())
            } else {
                (line.line_value(), line.igv_taxable_base(), igv_amount)
            };

            // Mismo criterio que en ubl.rs: invariante del caller, no se
            // aborta el documento si falta (ver comentario en
            // `crate::ubl::Invoice::to_xml`).
            let icbper = line.icbper();
            let pricing_reference = if affectation.is_gratuitous() {
                let reference_unit_value = natural_limited(
                    crate::ubl::parse_decimal(line.reference_unit_value.as_deref().unwrap_or("0.00")),
                    10,
                );
                format!(
                    r#"<cac:AlternativeConditionPrice><cbc:PriceAmount currencyID="{currency_code}">{v}</cbc:PriceAmount><cbc:PriceTypeCode>02</cbc:PriceTypeCode></cac:AlternativeConditionPrice>"#,
                    v = reference_unit_value,
                )
            } else {
                // Ver comentario extenso en `crate::ubl::Invoice::to_xml`:
                // mismo criterio (total de la linea entre cantidad,
                // incluido ICBPER, redondeado a 6 decimales, sin ceros
                // sobrantes).
                let quantity = crate::ubl::parse_decimal(&line.quantity);
                let unit_price_with_tax = if quantity > Decimal::ZERO {
                    ((line.line_value() + line.isc_amount() + igv_amount + icbper) / quantity)
                        .round_dp_with_strategy(6, rust_decimal::RoundingStrategy::MidpointAwayFromZero)
                } else {
                    Decimal::ZERO
                };
                format!(
                    r#"<cac:AlternativeConditionPrice><cbc:PriceAmount currencyID="{currency_code}">{v}</cbc:PriceAmount><cbc:PriceTypeCode>01</cbc:PriceTypeCode></cac:AlternativeConditionPrice>"#,
                    v = natural(unit_price_with_tax),
                )
            };

            let isc = line.isc_amount();
            let line_total_tax = tax_amount + icbper + isc;
            let discount = line.discount();

            let _ = write!(
                out,
                r#"<cac:{line_tag}>
<cbc:ID>{id}</cbc:ID>
<cbc:{quantity_tag} unitCode="{unit_code}">{quantity}</cbc:{quantity_tag}>
<cbc:LineExtensionAmount currencyID="{currency_code}">{line_value}</cbc:LineExtensionAmount>
<cac:PricingReference>
{pricing_reference}
</cac:PricingReference>
"#,
                id = i + 1,
                unit_code = esc(&line.unit_code),
                quantity = esc(&line.quantity),
                line_value = money(line_value),
            );

            if discount > Decimal::ZERO {
                if let Some(discount_code) = line.discount_code.as_deref() {
                let gross = line.gross_line_value();
                let factor = if gross > Decimal::ZERO { discount / gross } else { Decimal::ZERO };
                let _ = write!(
                    out,
                    r#"<cac:AllowanceCharge>
<cbc:ChargeIndicator>false</cbc:ChargeIndicator>
<cbc:AllowanceChargeReasonCode>{discount_code}</cbc:AllowanceChargeReasonCode>
<cbc:MultiplierFactorNumeric>{factor}</cbc:MultiplierFactorNumeric>
<cbc:Amount currencyID="{currency_code}">{discount}</cbc:Amount>
<cbc:BaseAmount currencyID="{currency_code}">{gross}</cbc:BaseAmount>
</cac:AllowanceCharge>
"#,
                    discount_code = esc(discount_code),
                    factor = natural_limited(factor, 5),
                    discount = natural(discount),
                    gross = natural(gross),
                );
                }
            }

            let _ = write!(
                out,
                r#"<cac:TaxTotal>
<cbc:TaxAmount currencyID="{currency_code}">{line_total_tax}</cbc:TaxAmount>
"#,
                line_total_tax = money(line_total_tax),
            );

            if let Some(isc_line) = &line.isc {
                let _ = write!(
                    out,
                    r#"<cac:TaxSubtotal>
<cbc:TaxableAmount currencyID="{currency_code}">{isc_base}</cbc:TaxableAmount>
<cbc:TaxAmount currencyID="{currency_code}">{isc}</cbc:TaxAmount>
<cac:TaxCategory>
<cbc:Percent>{isc_percent}</cbc:Percent>
<cbc:TierRange>{isc_system_type_code}</cbc:TierRange>
<cac:TaxScheme><cbc:ID>2000</cbc:ID><cbc:Name>ISC</cbc:Name><cbc:TaxTypeCode>EXC</cbc:TaxTypeCode></cac:TaxScheme>
</cac:TaxCategory>
</cac:TaxSubtotal>
"#,
                    isc_base = money(crate::ubl::parse_decimal(&isc_line.base_amount)),
                    isc = money(isc),
                    isc_percent = esc(&isc_line.percent),
                    isc_system_type_code = esc(&isc_line.system_type_code),
                );
            }

            let _ = write!(
                out,
                r#"<cac:TaxSubtotal>
<cbc:TaxableAmount currencyID="{currency_code}">{tax_taxable_amount}</cbc:TaxableAmount>
<cbc:TaxAmount currencyID="{currency_code}">{tax_amount}</cbc:TaxAmount>
<cac:TaxCategory>
<cbc:Percent>{igv_percent}</cbc:Percent>
<cbc:TaxExemptionReasonCode>{tax_exemption_reason_code}</cbc:TaxExemptionReasonCode>
<cac:TaxScheme><cbc:ID>{scheme_id}</cbc:ID><cbc:Name>{scheme_name}</cbc:Name><cbc:TaxTypeCode>{scheme_code}</cbc:TaxTypeCode></cac:TaxScheme>
</cac:TaxCategory>
</cac:TaxSubtotal>
"#,
                tax_amount = money(tax_amount),
                tax_taxable_amount = money(tax_taxable_amount),
                igv_percent = esc(&line.igv_percent),
                tax_exemption_reason_code = esc(&line.tax_exemption_reason_code),
            );

            if !icbper.is_zero() {
                let _ = write!(
                    out,
                    r#"<cac:TaxSubtotal>
<cbc:TaxAmount currencyID="{currency_code}">{icbper}</cbc:TaxAmount>
<cbc:BaseUnitMeasure unitCode="NIU">{quantity}</cbc:BaseUnitMeasure>
<cac:TaxCategory>
<cbc:PerUnitAmount currencyID="{currency_code}">{per_unit}</cbc:PerUnitAmount>
<cac:TaxScheme><cbc:ID>7152</cbc:ID><cbc:Name>ICBPER</cbc:Name><cbc:TaxTypeCode>OTH</cbc:TaxTypeCode></cac:TaxScheme>
</cac:TaxCategory>
</cac:TaxSubtotal>
"#,
                    icbper = money(icbper),
                    quantity = esc(&line.quantity),
                    per_unit = money(line.icbper_per_unit()),
                );
            }

            out.push_str("</cac:TaxTotal>\n<cac:Item>\n");
            let _ = writeln!(out, "<cbc:Description><![CDATA[{}]]></cbc:Description>", line.description);
            if let Some(product_code) = &line.product_code {
                let _ = writeln!(out, "<cac:SellersItemIdentification><cbc:ID>{}</cbc:ID></cac:SellersItemIdentification>", esc(product_code));
            }
            out.push_str("</cac:Item>\n");

            let _ = write!(
                out,
                r#"<cac:Price><cbc:PriceAmount currencyID="{currency_code}">{unit_value}</cbc:PriceAmount></cac:Price>
</cac:{line_tag}>
"#,
                unit_value = esc(&line.unit_value),
            );
        }

        let _ = write!(out, "</{root_tag}>\n");
        Ok(out)
    }
}
