//! Guia de Remision Electronica (GRE), formato 2022 (misma plantilla que
//! usa la referencia PHP), alcance Guia del Remitente (`DespatchAdviceTypeCode` "09").
//!
//! Mismo alcance que el mapeador de Guia de Remision equivalente en
//! apis.admin: motivo de traslado libre (catalogo 20), modalidad de
//! traslado publica (transportista) o privada (vehiculo + choferes) -
//! mutuamente excluyentes, igual que alla -, sin comprador/tercero ni
//! puerto/aeropuerto (fuera del alcance ya elegido en ese proyecto). No
//! reinventa el recorte: replica el que ya esta probado en produccion.
//!
//! A diferencia de Factura/Nota, este generador NO se probo con un envio
//! real aceptado por SUNAT: desde 2023 SUNAT exige que toda Guia de
//! Remision se envie por su API REST (OAuth2 + JSON/multipart), no por el
//! webservice SOAP `billService` que usan Factura/Nota/GRE-legado.
//! Confirmado en vivo contra `soap::GRE_BETA_ENDPOINT`: con este mismo XML
//! (formato 2.0/2022) SUNAT devuelve el rechazo 2112 ("La version del
//! documento no es correcta"); probando el formato anterior
//! (`CustomizationID` 1.0) el rechazo pasa a ser 1085 ("Debe enviar las
//! guias de remision por el nuevo sistema de recepcion de guias
//! electronicas") -- es decir, el SOAP esta completamente retirado para
//! GRE, sin importar el formato. El envio real va por `crate::gre_rest`
//! (API REST de GRE 2.0, OAuth2 + JSON) usando este mismo XML firmado;
//! ver el docblock de ese modulo para el alcance de lo que si se pudo
//! probar en vivo.

use crate::ubl::{esc, parse_decimal, validate_decimal, Customer, InvalidAmount, Issuer};
use std::fmt::Write as _;

pub const DOCUMENT_TYPE_GUIA_REMITENTE: &str = "09";

/// Modalidad de traslado, catalogo SUNAT 18. "01" publico (transportista
/// de terceros); cualquier otro valor ("02" tipicamente) privado (vehiculo
/// propio + choferes).
const MODO_TRASLADO_PUBLICO: &str = "01";

pub struct Direction {
    pub ubigeo: String,
    pub address: String,
}

pub struct Carrier {
    pub document_type_code: String,
    pub document_number: String,
    pub name: String,
    pub mtc_registration_number: Option<String>,
}

pub struct Vehicle {
    pub plate: String,
    pub circulation_permit: Option<String>,
}

pub struct Driver {
    /// "Principal" o "Secundario".
    pub kind: String,
    pub document_type_code: String,
    pub document_number: String,
    pub first_name: String,
    pub last_name: String,
    pub license: String,
}

pub struct DespatchDetail {
    pub code: String,
    pub description: String,
    pub unit_code: String,
    pub quantity: String,
    pub sunat_product_code: Option<String>,
}

pub struct Shipment {
    /// Catalogo SUNAT 20 (motivo de traslado), p.ej. "01" venta.
    pub transfer_reason_code: String,
    pub transfer_description: Option<String>,
    pub gross_weight: String,
    pub weight_unit_code: String,
    pub total_packages: Option<String>,
    /// Catalogo SUNAT 18 (modalidad de traslado).
    pub transport_mode_code: String,
    pub transfer_start_date: String,
    /// Some solo si `transport_mode_code` es publico.
    pub carrier: Option<Carrier>,
    /// Some solo si `transport_mode_code` es privado.
    pub vehicle: Option<Vehicle>,
    pub drivers: Vec<Driver>,
    pub departure: Direction,
    pub arrival: Direction,
}

impl Shipment {
    fn is_public(&self) -> bool {
        self.transport_mode_code == MODO_TRASLADO_PUBLICO
    }
}

pub struct Despatch {
    pub serie: String,
    pub numero: String,
    pub issue_date: String,
    pub issue_time: String,
    pub issuer: Issuer,
    pub recipient: Customer,
    pub shipment: Shipment,
    pub details: Vec<DespatchDetail>,
}

fn weight(s: &str) -> String {
    // `round_dp` solo reduce la escala si hace falta, no la aumenta: un
    // peso como "150.5" se queda en 1 decimal en vez de forzar los 3 que
    // UBL espera. Si el peso trae mas de 3 decimales, hay que redondearlo
    // primero (misma estrategia "hacia arriba en magnitud" que `money`,
    // nunca redondeo bancario) antes de `rescale`, que solo fuerza la
    // escala exacta sin redondear -- truncaria en silencio si no se
    // redondea antes.
    let mut d = parse_decimal(s).round_dp_with_strategy(3, rust_decimal::RoundingStrategy::MidpointAwayFromZero);
    d.rescale(3);
    d.to_string()
}

impl Despatch {
    /// Serializa a UBL 2.1 `<DespatchAdvice>`, con un
    /// `<ext:ExtensionContent></ext:ExtensionContent>` vacio listo para
    /// `crate::xmldsig::sign_ubl`. `Err(InvalidAmount)` si `gross_weight`
    /// no es un decimal valido.
    pub fn to_xml(&self) -> Result<String, InvalidAmount> {
        validate_decimal("shipment.gross_weight", &self.shipment.gross_weight)?;

        let shipment = &self.shipment;
        let mut out = String::new();

        let _ = write!(
            out,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<DespatchAdvice xmlns="urn:oasis:names:specification:ubl:schema:xsd:DespatchAdvice-2" xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2" xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2" xmlns:ext="urn:oasis:names:specification:ubl:schema:xsd:CommonExtensionComponents-2">
<ext:UBLExtensions><ext:UBLExtension><ext:ExtensionContent></ext:ExtensionContent></ext:UBLExtension></ext:UBLExtensions>
<cbc:UBLVersionID>2.1</cbc:UBLVersionID>
<cbc:CustomizationID>2.0</cbc:CustomizationID>
<cbc:ID>{serie}-{numero}</cbc:ID>
<cbc:IssueDate>{issue_date}</cbc:IssueDate>
<cbc:IssueTime>{issue_time}</cbc:IssueTime>
<cbc:DespatchAdviceTypeCode listAgencyName="PE:SUNAT" listName="Tipo de Documento" listURI="urn:pe:gob:sunat:cpe:see:gem:catalogos:catalogo01">{document_type_code}</cbc:DespatchAdviceTypeCode>
<cac:Signature>
<cbc:ID>SIGN{ruc}</cbc:ID>
<cac:SignatoryParty>
<cac:PartyIdentification><cbc:ID>{ruc}</cbc:ID></cac:PartyIdentification>
<cac:PartyName><cbc:Name><![CDATA[{razon_social}]]></cbc:Name></cac:PartyName>
</cac:SignatoryParty>
<cac:DigitalSignatureAttachment><cac:ExternalReference><cbc:URI>#GREENTER-SIGN</cbc:URI></cac:ExternalReference></cac:DigitalSignatureAttachment>
</cac:Signature>
<cac:DespatchSupplierParty>
<cac:Party>
<cac:PartyIdentification><cbc:ID schemeID="6" schemeName="Documento de Identidad" schemeAgencyName="PE:SUNAT" schemeURI="urn:pe:gob:sunat:cpe:see:gem:catalogos:catalogo06">{ruc}</cbc:ID></cac:PartyIdentification>
<cac:PartyLegalEntity><cbc:RegistrationName><![CDATA[{razon_social}]]></cbc:RegistrationName></cac:PartyLegalEntity>
</cac:Party>
</cac:DespatchSupplierParty>
<cac:DeliveryCustomerParty>
<cac:Party>
<cac:PartyIdentification><cbc:ID schemeID="{cust_tipo_doc}" schemeName="Documento de Identidad" schemeAgencyName="PE:SUNAT" schemeURI="urn:pe:gob:sunat:cpe:see:gem:catalogos:catalogo06">{cust_num_doc}</cbc:ID></cac:PartyIdentification>
<cac:PartyLegalEntity><cbc:RegistrationName><![CDATA[{cust_razon_social}]]></cbc:RegistrationName></cac:PartyLegalEntity>
</cac:Party>
</cac:DeliveryCustomerParty>
<cac:Shipment>
<cbc:ID>SUNAT_Envio</cbc:ID>
<cbc:HandlingCode listAgencyName="PE:SUNAT" listName="Motivo de traslado" listURI="urn:pe:gob:sunat:cpe:see:gem:catalogos:catalogo20">{transfer_reason_code}</cbc:HandlingCode>
"#,
            serie = esc(&self.serie),
            numero = esc(&self.numero),
            issue_date = esc(&self.issue_date),
            issue_time = esc(&self.issue_time),
            document_type_code = DOCUMENT_TYPE_GUIA_REMITENTE,
            ruc = esc(&self.issuer.ruc),
            // Dentro de CDATA el texto va tal cual (sin escapar): ver
            // comentario extenso en `crate::ubl::Invoice::to_xml`.
            razon_social = &self.issuer.razon_social,
            cust_tipo_doc = esc(&self.recipient.tipo_doc),
            cust_num_doc = esc(&self.recipient.num_doc),
            cust_razon_social = &self.recipient.razon_social,
            transfer_reason_code = esc(&shipment.transfer_reason_code),
        );

        if let Some(desc) = &shipment.transfer_description {
            let _ = writeln!(out, "<cbc:HandlingInstructions>{}</cbc:HandlingInstructions>", esc(desc));
        }
        let _ = writeln!(
            out,
            r#"<cbc:GrossWeightMeasure unitCode="{unit}">{weight}</cbc:GrossWeightMeasure>"#,
            unit = esc(&shipment.weight_unit_code),
            weight = weight(&shipment.gross_weight),
        );
        if let Some(packages) = &shipment.total_packages {
            let _ = writeln!(out, "<cbc:TotalTransportHandlingUnitQuantity>{}</cbc:TotalTransportHandlingUnitQuantity>", esc(packages));
        }

        let _ = writeln!(
            out,
            r#"<cac:ShipmentStage>
<cbc:TransportModeCode listName="Modalidad de traslado" listAgencyName="PE:SUNAT" listURI="urn:pe:gob:sunat:cpe:see:gem:catalogos:catalogo18">{mode}</cbc:TransportModeCode>
<cac:TransitPeriod><cbc:StartDate>{start}</cbc:StartDate></cac:TransitPeriod>"#,
            mode = esc(&shipment.transport_mode_code),
            start = esc(&shipment.transfer_start_date),
        );

        // Invariante del caller (mutuamente excluyente con los choferes
        // del `else`, ver `Shipment::is_public`): si declara modalidad
        // publica pero no trae transportista, se omite el bloque en vez
        // de abortar el documento completo.
        if let Some(carrier) = shipment.is_public().then(|| shipment.carrier.as_ref()).flatten() {
            let _ = write!(
                out,
                r#"<cac:CarrierParty>
<cac:PartyIdentification><cbc:ID schemeID="{tipo_doc}">{num_doc}</cbc:ID></cac:PartyIdentification>
<cac:PartyLegalEntity><cbc:RegistrationName><![CDATA[{name}]]></cbc:RegistrationName>"#,
                tipo_doc = esc(&carrier.document_type_code),
                num_doc = esc(&carrier.document_number),
                name = &carrier.name,
            );
            // `cbc:CompanyID` no esta condicionado en la plantilla real
            // (`despatch2022.xml.twig`): se imprime siempre que haya
            // `CarrierParty`, vacio si no hay registro MTC, nunca se omite.
            let _ = write!(
                out,
                "<cbc:CompanyID>{}</cbc:CompanyID>",
                esc(carrier.mtc_registration_number.as_deref().unwrap_or("")),
            );
            out.push_str("</cac:PartyLegalEntity>\n</cac:CarrierParty>\n");
        } else if !shipment.is_public() {
            // No existe en esta libreria un campo equivalente a
            // "fecha de entrega de bienes" (`envio.fecEntregaBienes`),
            // que es lo que realmente condiciona `cac:LoadingTransportEvent`
            // en la plantilla real -- no el modo de transporte en si. Sin
            // ese dato real que lo sustente, no se emite el bloque (en vez
            // de inventar una fecha a partir de `transfer_start_date`, que
            // es un campo distinto).
            for driver in &shipment.drivers {
                let _ = write!(
                    out,
                    r#"<cac:DriverPerson>
<cbc:ID schemeID="{tipo_doc}" schemeName="Documento de Identidad" schemeAgencyName="PE:SUNAT" schemeURI="urn:pe:gob:sunat:cpe:see:gem:catalogos:catalogo06">{num_doc}</cbc:ID>
<cbc:FirstName>{first_name}</cbc:FirstName>
<cbc:FamilyName>{last_name}</cbc:FamilyName>
<cbc:JobTitle>{kind}</cbc:JobTitle>
<cac:IdentityDocumentReference><cbc:ID>{license}</cbc:ID></cac:IdentityDocumentReference>
</cac:DriverPerson>
"#,
                    tipo_doc = esc(&driver.document_type_code),
                    num_doc = esc(&driver.document_number),
                    first_name = esc(&driver.first_name),
                    last_name = esc(&driver.last_name),
                    kind = esc(&driver.kind),
                    license = esc(&driver.license),
                );
            }
        }

        let _ = write!(
            out,
            r#"</cac:ShipmentStage>
<cac:Delivery>
<cac:DeliveryAddress>
<cbc:ID schemeAgencyName="PE:INEI" schemeName="Ubigeos">{arrival_ubigeo}</cbc:ID>
<cac:AddressLine><cbc:Line>{arrival_address}</cbc:Line></cac:AddressLine>
</cac:DeliveryAddress>
<cac:Despatch>
<cac:DespatchAddress>
<cbc:ID schemeAgencyName="PE:INEI" schemeName="Ubigeos">{departure_ubigeo}</cbc:ID>
<cac:AddressLine><cbc:Line>{departure_address}</cbc:Line></cac:AddressLine>
</cac:DespatchAddress>
</cac:Despatch>
</cac:Delivery>
"#,
            arrival_ubigeo = esc(&shipment.arrival.ubigeo),
            arrival_address = esc(&shipment.arrival.address),
            departure_ubigeo = esc(&shipment.departure.ubigeo),
            departure_address = esc(&shipment.departure.address),
        );

        if let Some(vehicle) = &shipment.vehicle {
            let _ = write!(
                out,
                r#"<cac:TransportHandlingUnit>
<cac:TransportEquipment>
<cbc:ID>{plate}</cbc:ID>
"#,
                plate = esc(&vehicle.plate),
            );
            if let Some(permit) = &vehicle.circulation_permit {
                let _ = write!(
                    out,
                    "<cac:ApplicableTransportMeans><cbc:RegistrationNationalityID>{}</cbc:RegistrationNationalityID></cac:ApplicableTransportMeans>\n",
                    esc(permit),
                );
            }
            out.push_str("</cac:TransportEquipment>\n</cac:TransportHandlingUnit>\n");
        }

        out.push_str("</cac:Shipment>\n");

        for (i, detail) in self.details.iter().enumerate() {
            let _ = write!(
                out,
                r#"<cac:DespatchLine>
<cbc:ID>{id}</cbc:ID>
<cbc:DeliveredQuantity unitCode="{unit_code}">{quantity}</cbc:DeliveredQuantity>
<cac:OrderLineReference><cbc:LineID>{id}</cbc:LineID></cac:OrderLineReference>
<cac:Item>
<cbc:Description><![CDATA[{description}]]></cbc:Description>
<cac:SellersItemIdentification><cbc:ID>{code}</cbc:ID></cac:SellersItemIdentification>
"#,
                id = i + 1,
                unit_code = esc(&detail.unit_code),
                quantity = esc(&detail.quantity),
                description = &detail.description,
                code = esc(&detail.code),
            );
            if let Some(sunat_code) = &detail.sunat_product_code {
                let _ = write!(
                    out,
                    r#"<cac:CommodityClassification><cbc:ItemClassificationCode listID="UNSPSC" listAgencyName="GS1 US" listName="Item Classification">{}</cbc:ItemClassificationCode></cac:CommodityClassification>
"#,
                    esc(sunat_code),
                );
            }
            out.push_str("</cac:Item>\n</cac:DespatchLine>\n");
        }

        out.push_str("</DespatchAdvice>\n");
        Ok(out)
    }
}
