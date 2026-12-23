//! Generacion de UBL 2.1 para Factura/Boleta (Invoice): operaciones
//! Gravadas, Exoneradas, Inafectas y Gratuitas (catalogo SUNAT 07, codigos
//! 10/11-16/17/20/21/30-37/40), ICBPER, ISC (catalogo 08), descuento
//! global y por item (catalogo 53), Detraccion (catalogo 54) y
//! Percepcion (catalogo 53, 51/52/53). Sin cargos, guias relacionadas ni
//! anticipos. El monto de Percepcion no se calcula: quien llama ya lo
//! trae calculado (ver docblock de `Perception`; la formula exacta de
//! redondeo del regimen no se pudo confirmar en vivo, ver README).
//!
//! La clasificacion y las reglas de calculo (que campos van en cero para
//! una operacion gratuita, que categoria aporta a que total del
//! encabezado, que TaxScheme corresponde a cada codigo) replican
//! exactamente las de `app/Services/ElectronicDocumentTaxValidator.php` y
//! de la funcion equivalente de la referencia PHP en apis.admin,
//! no son una reinvencion: ese es el comportamiento ya validado en
//! produccion contra SUNAT.
//!
//! La estructura de etiquetas replica la plantilla real que usa la
//! referencia PHP (`invoice2.1.xml.twig`): mismo orden de bloques, mismos
//! nombres. XML es insensible a espacios en blanco fuera de nodos de texto,
//! asi que no se busca igualdad byte a byte con esa salida aqui (eso si
//! importa, y ya se probo, en la firma -- ver `xmldsig.rs`).

use rust_decimal::Decimal;
use std::fmt::Write as _;

pub struct Address {
    pub ubigeo: String,
    pub cod_local: String,
    pub provincia: String,
    pub departamento: String,
    pub distrito: String,
    pub direccion: String,
    pub codigo_pais: String,
}

pub struct Issuer {
    pub ruc: String,
    pub razon_social: String,
    pub address: Address,
    /// Nombre comercial (`cac:PartyName`, distinto de la razon social).
    /// `None` omite el bloque, igual que `{% if emp.nombreComercial %}`.
    pub commercial_name: Option<String>,
    /// `cac:Contact`: el bloque solo se emite si al menos uno de los dos
    /// esta presente, igual que `{% if emp.email or emp.telephone %}`.
    pub phone: Option<String>,
    pub email: Option<String>,
}

/// Direccion del cliente (`cac:AccountingCustomerParty/.../RegistrationAddress`),
/// mas simple que la del emisor: sin provincia/departamento/distrito
/// (`notacr2.1.xml.twig`/`invoice2.1.xml.twig` no los piden para el
/// cliente, solo para el emisor).
pub struct CustomerAddress {
    /// `cbc:ID` (ubigeo): opcional, igual que `{% if addr.ubigueo %}`.
    pub ubigeo: Option<String>,
    pub direccion: String,
    pub codigo_pais: String,
}

pub struct Customer {
    pub tipo_doc: String,
    pub num_doc: String,
    pub razon_social: String,
    /// `None` omite `cac:RegistrationAddress`, igual que
    /// `{% if client.address %}`.
    pub address: Option<CustomerAddress>,
}

/// Clasificacion tributaria de una linea, catalogo SUNAT 07. Cada variante
/// agrupa varios codigos reales (p.ej. "Gravado - Retiro por premio" y
/// "Gravado - Bonificaciones" son ambos `GravadoGratuito`): lo que cambia
/// el calculo es la categoria, no el motivo puntual dentro de ella.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TaxAffectation {
    Gravado,
    Exonerado,
    Inafecto,
    GravadoGratuito,
    ExoneradoGratuito,
    InafectoGratuito,
}

impl TaxAffectation {
    /// Mismo mapeo que `ElectronicDocumentTaxValidator::SUPPORTED_IGV_TYPES`.
    pub fn from_code(code: &str) -> Option<Self> {
        Some(match code {
            "10" => Self::Gravado,
            "20" => Self::Exonerado,
            "30" => Self::Inafecto,
            "11" | "12" | "13" | "14" | "15" | "16" => Self::GravadoGratuito,
            "21" => Self::ExoneradoGratuito,
            "31" | "32" | "33" | "34" | "35" | "36" | "37" => Self::InafectoGratuito,
            _ => return None,
        })
    }

    pub fn is_gratuitous(self) -> bool {
        matches!(self, Self::GravadoGratuito | Self::ExoneradoGratuito | Self::InafectoGratuito)
    }

    /// true si la categoria (oneroso) o su base (gratuito) es Gravado: la
    /// unica que realmente calcula IGV distinto de cero.
    pub(crate) fn charges_igv(self) -> bool {
        matches!(self, Self::Gravado | Self::GravadoGratuito)
    }

    /// Mismo switch que `TributoFunction::getCode()`: el TaxScheme de cada
    /// linea depende del CODIGO puntual (10/17/20/30/40 tienen su propio
    /// esquema; todo lo demas -incluidas TODAS las gratuitas- cae en el
    /// esquema generico "GRA").
    pub(crate) fn tax_scheme_for_code(code: &str) -> (&'static str, &'static str, &'static str) {
        match code {
            "10" => ("1000", "IGV", "VAT"),
            "17" => ("1016", "IVAP", "VAT"),
            "20" => ("9997", "EXO", "VAT"),
            "30" => ("9998", "INA", "FRE"),
            "40" => ("9995", "EXP", "FRE"),
            _ => ("9996", "GRA", "FRE"),
        }
    }
}

pub struct InvoiceLine {
    pub description: String,
    pub unit_code: String,
    pub quantity: String,
    /// Codigo de afectacion IGV, catalogo SUNAT 07.
    pub tax_exemption_reason_code: String,
    /// Porcentaje de IGV (p.ej. "18.00"). Debe ser 0 para
    /// Exonerado/Inafecto; para Gratuito es el porcentaje usado solo para
    /// el calculo referencial (`reference_igv_amount`).
    pub igv_percent: String,
    /// Precio unitario NETO realmente cobrado. Debe ser "0.00" en
    /// operaciones gratuitas (no hay contraprestacion).
    pub unit_value: String,
    /// Valor de mercado referencial por unidad. Obligatorio (Some) solo en
    /// operaciones gratuitas; debe ser `None` en operaciones onerosas.
    pub reference_unit_value: Option<String>,
    /// ICBPER (Impuesto al Consumo de Bolsas de Plastico): monto fijo de
    /// la linea, independiente del IGV (no toca la base ni el calculo de
    /// IGV de esta linea). `None`/cero si la linea no es una bolsa.
    pub icbper_amount: Option<String>,
    /// Descuento por item (catalogo SUNAT 53, solo "00" -afecta la base
    /// del IGV-): resta de `line_value()`/la base del IGV de esta linea.
    /// `None` en operaciones gratuitas (mutuamente excluyente con
    /// `reference_unit_value`, igual que en
    /// `ElectronicDocumentTaxValidator` en apis.admin).
    pub discount_amount: Option<String>,
    pub discount_code: Option<String>,
    /// ISC (Impuesto Selectivo al Consumo): `None` si la linea no esta
    /// afecta. Independiente del IGV (no toca `line_value()`/su base),
    /// igual que ICBPER -- confirmado contra `invoice2.1.xml.twig`
    /// (`detail.isc`/`detail.mtoBaseIsc`): es su propio `TaxSubtotal`
    /// dentro del mismo `TaxTotal` de la linea.
    pub isc: Option<Isc>,
    /// Codigo de producto propio del emisor (`cac:Item/cac:SellersItemIdentification`).
    /// `None` omite el bloque, igual que `{% if detail.codProducto %}`.
    pub product_code: Option<String>,
}

/// ISC (Impuesto Selectivo al Consumo), catalogo SUNAT 08 (sistema de
/// calculo). A diferencia de IGV/ICBPER, esta libreria no decide que
/// bienes estan afectos ni calcula el monto: quien llama ya trae
/// `amount`/`base_amount` calculados (mismo criterio que el resto de
/// impuestos aditivos de esta libreria).
pub struct Isc {
    pub amount: String,
    pub base_amount: String,
    pub percent: String,
    /// Catalogo SUNAT 08: "01" al valor, "02" monto fijo, "03" precio de
    /// venta al publico.
    pub system_type_code: String,
}

impl InvoiceLine {
    pub(crate) fn affectation(&self) -> TaxAffectation {
        // Invariante de construccion de la libreria: todo `InvoiceLine` se
        // valida contra el catalogo 07 antes de usarse (ver
        // `is_valid_document_type`/catalogo en `catalogs.rs` -- el caller
        // es responsable de pasar un codigo valido, igual que con el
        // resto de catalogos que esta libreria no revalida en runtime).
        // Si el codigo es invalido, se trata como "sin afectacion" en vez
        // de abortar el proceso completo.
        TaxAffectation::from_code(&self.tax_exemption_reason_code).unwrap_or(TaxAffectation::Inafecto)
    }

    /// Valor de venta BRUTO de la linea (cantidad x precio unitario neto,
    /// sin descontar `discount_amount`). Es el `BaseAmount` del
    /// `AllowanceCharge` por item, nunca la base del IGV.
    pub(crate) fn gross_line_value(&self) -> Decimal {
        parse_decimal(&self.quantity) * parse_decimal(&self.unit_value)
    }

    pub(crate) fn discount(&self) -> Decimal {
        parse_decimal(self.discount_amount.as_deref().unwrap_or("0"))
    }

    /// Base del IGV de la linea (`LineExtensionAmount`): bruto menos el
    /// descuento por item. Cero en operaciones gratuitas (no declaran
    /// descuento, ver docblock de `discount_amount`).
    pub(crate) fn line_value(&self) -> Decimal {
        self.gross_line_value() - self.discount()
    }

    /// Base del IGV: valor de venta neto mas ISC -- el ISC pasa a formar
    /// parte de la base imponible del IGV para bienes afectos a ambos
    /// (confirmado contra un rechazo real de SUNAT beta, fault 3272, al
    /// declarar la base del IGV sin sumar el ISC de la misma linea).
    pub(crate) fn igv_taxable_base(&self) -> Decimal {
        self.line_value() + self.isc_amount()
    }

    /// IGV realmente trasladado al cliente: solo Gravado (oneroso) lo
    /// calcula; toda operacion gratuita traslada IGV cero (el fisco lo
    /// asume aparte, por eso existe `reference_igv_amount`).
    pub(crate) fn igv_amount(&self) -> Decimal {
        let affectation = self.affectation();
        if affectation.is_gratuitous() || !affectation.charges_igv() {
            return Decimal::ZERO;
        }
        self.igv_taxable_base() * parse_decimal(&self.igv_percent) / Decimal::ONE_HUNDRED
    }

    /// Solo gratuito: valor de mercado total de la linea.
    pub(crate) fn reference_line_value(&self) -> Decimal {
        parse_decimal(&self.quantity)
            * parse_decimal(self.reference_unit_value.as_deref().unwrap_or("0"))
    }

    /// Solo gratuito: IGV que hubiera correspondido de ser onerosa, segun
    /// la categoria base (Gravado/Exonerado/Inafecto). Es el que entra al
    /// TaxSubtotal "GRA" del encabezado (`mtoIGVGratuitas`), nunca al
    /// TaxAmount pagadero.
    pub(crate) fn reference_igv_amount(&self) -> Decimal {
        if !self.affectation().charges_igv() {
            return Decimal::ZERO;
        }
        self.reference_line_value() * parse_decimal(&self.igv_percent) / Decimal::ONE_HUNDRED
    }

    /// ICBPER de la linea (monto fijo, cero si no aplica).
    pub(crate) fn icbper(&self) -> Decimal {
        parse_decimal(self.icbper_amount.as_deref().unwrap_or("0"))
    }

    /// Tasa de ICBPER por unidad (`cac:TaxCategory/cbc:PerUnitAmount`):
    /// el monto fijo de la linea repartido entre la cantidad.
    pub(crate) fn icbper_per_unit(&self) -> Decimal {
        let quantity = parse_decimal(&self.quantity);
        if quantity.is_zero() {
            return Decimal::ZERO;
        }
        self.icbper() / quantity
    }

    /// ISC de la linea (cero si no aplica).
    pub(crate) fn isc_amount(&self) -> Decimal {
        self.isc.as_ref().map(|i| parse_decimal(&i.amount)).unwrap_or(Decimal::ZERO)
    }

    /// Valida todos los campos de monto/cantidad de la linea ANTES de que
    /// cualquier otro metodo de este `impl` los parsee (todos usan
    /// `parse_decimal`, que ya no revalida -- ver `InvalidAmount`).
    pub(crate) fn validate_amounts(&self) -> Result<(), InvalidAmount> {
        validate_decimal("quantity", &self.quantity)?;
        validate_decimal("unit_value", &self.unit_value)?;
        validate_decimal("igv_percent", &self.igv_percent)?;
        if let Some(v) = &self.reference_unit_value {
            validate_decimal("reference_unit_value", v)?;
        }
        if let Some(v) = &self.discount_amount {
            validate_decimal("discount_amount", v)?;
        }
        if let Some(v) = &self.icbper_amount {
            validate_decimal("icbper_amount", v)?;
        }
        if let Some(isc) = &self.isc {
            validate_decimal("isc.amount", &isc.amount)?;
            validate_decimal("isc.base_amount", &isc.base_amount)?;
        }
        Ok(())
    }
}

/// Percepcion (catalogo SUNAT 53, codigos 51/52/53): bloque opcional a
/// nivel documento, exclusivo de Factura/Boleta (mismo guard que
/// `Detraction`: el modelo de Factura de la referencia PHP no declara
/// este campo en su clase base compartida con Nota).
pub struct Perception {
    /// Catalogo 53: "51" venta interna, "52" adquisicion de combustible,
    /// "53" tasa especial.
    pub code: String,
    pub percent: String,
    pub amount: String,
    /// Base sobre la que se calculo `amount` (normalmente el total de
    /// venta, IGV incluido).
    pub base_amount: String,
}

/// Detraccion (SPOT, catalogo SUNAT 54): bloque opcional, exclusivo de
/// Factura/Boleta (mismo motivo que `Perception`: no declarado en la
/// clase base compartida con Nota, por eso no existe en `note.rs`).
pub struct Detraction {
    /// Codigo de bien/servicio sujeto a detraccion (catalogo 54).
    pub code: String,
    pub percent: String,
    pub amount: String,
    pub bank_account: String,
    /// Catalogo SUNAT 59 (medio de pago).
    pub payment_method_code: String,
}

/// Una cuota de una venta al credito (`cac:PaymentTerms` con
/// `PaymentMeansID` "CuotaNNN"). Ver `PaymentTerm::Credit`.
pub struct Installment {
    pub amount: String,
    pub due_date: String,
}

/// Forma de pago (`doc.formaPago`/`doc.cuotas` en la referencia PHP): "recibida como
/// dato" igual que `operation_type_code` en `Invoice` -- esta libreria no
/// decide si una venta es al contado o al credito, ni calcula el monto de
/// cada cuota.
pub enum PaymentTerm {
    /// `<cac:PaymentTerms><cbc:PaymentMeansID>Contado</cbc:PaymentMeansID></cac:PaymentTerms>`.
    Cash,
    /// Un `<cac:PaymentTerms>` con `PaymentMeansID` "Credito" (monto: el
    /// total del comprobante, igual que `FormaPagoCredito`), seguido de un
    /// `<cac:PaymentTerms>` por cada cuota ("CuotaNNN", numeradas desde 001).
    Credit(Vec<Installment>),
}

pub struct Invoice {
    /// "01" factura, "03" boleta.
    pub document_type_code: String,
    pub serie: String,
    pub numero: String,
    pub issue_date: String,
    pub issue_time: String,
    pub currency_code: String,
    /// Catalogo SUNAT 51 (tipo de operacion: "0101" venta interna, "1001"
    /// sujeta a detraccion, "2001" sujeta a percepcion, etc.). Recibido tal
    /// cual del caller -esta libreria no lo infiere de `detraction`/
    /// `perception`-, igual que el resto de catalogos que no revalida en
    /// runtime.
    pub operation_type_code: String,
    pub issuer: Issuer,
    pub customer: Customer,
    pub lines: Vec<InvoiceLine>,
    pub payment_term: PaymentTerm,
    pub detraction: Option<Detraction>,
    /// Catalogo SUNAT 53, solo "02" (descuento global, afecta la base del
    /// IGV) esta soportado -el resto del catalogo (cargos, anticipos,
    /// descuentos que no afectan la base) queda fuera de este alcance,
    /// igual que en `ElectronicDocumentTaxValidator::assertGlobalDiscountValid()`
    /// en apis.admin-.
    pub global_discount_amount: Option<String>,
    pub global_discount_code: Option<String>,
    pub perception: Option<Perception>,
}

pub(crate) fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Un campo de monto/cantidad que el caller paso no es un decimal valido.
/// `to_xml()` valida TODOS los montos de un comprobante antes de generar
/// una sola linea de XML (ver `validate_decimal`/`InvoiceLine::validate_amounts`):
/// un string invalido ya no se silencia como cero (eso generaria un
/// comprobante con montos equivocados hacia SUNAT), se rechaza temprano
/// con el campo y el valor exactos que fallaron.
#[derive(Debug)]
pub struct InvalidAmount {
    pub field: &'static str,
    pub value: String,
}

impl std::fmt::Display for InvalidAmount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "el campo \"{}\" no es un monto/cantidad valido: \"{}\"", self.field, self.value)
    }
}

impl std::error::Error for InvalidAmount {}

/// Valida que `s` sea un decimal exacto antes de que `parse_decimal` (que
/// nunca falla) lo use. Ver `InvalidAmount`.
pub(crate) fn validate_decimal(field: &'static str, s: &str) -> Result<(), InvalidAmount> {
    match s.parse::<Decimal>() {
        Ok(_) => Ok(()),
        Err(_) => Err(InvalidAmount { field, value: s.to_string() }),
    }
}

/// Parsea un monto que ya se valido con `validate_decimal` (`to_xml()`
/// valida todos los campos de monto/cantidad antes de llamar a cualquier
/// metodo que use este parseo -- ver `InvoiceLine::validate_amounts`).
/// Nunca `f64`/punto flotante: SUNAT valida montos con formulas exactas,
/// y ya se confirmo en vivo -fault 3270/3272- que un redondeo distinto al
/// esperado causa un rechazo. Un string invalido se trata como cero solo
/// como ultimo recurso (no deberia ocurrir si `to_xml()` ya valido).
pub(crate) fn parse_decimal(s: &str) -> Decimal {
    s.parse().unwrap_or(Decimal::ZERO)
}

pub(crate) fn money(v: Decimal) -> String {
    // `round_dp` solo reduce la escala si hace falta, nunca la aumenta
    // (p.ej. "100" se quedaria en "100" en vez de "100.00"): hace falta
    // `rescale` para forzar siempre 2 decimales. La estrategia de
    // redondeo de empates debe ser "hacia arriba en magnitud" (0.125 ->
    // 0.13), igual que SUNAT y la referencia PHP -- el default de `round_dp` es
    // redondeo bancario (0.125 -> 0.12, al par mas cercano), que
    // produciria un monto distinto al que SUNAT espera.
    let mut v = v.round_dp_with_strategy(2, rust_decimal::RoundingStrategy::MidpointAwayFromZero);
    v.rescale(2);
    v.to_string()
}

/// Formato "natural" de la referencia PHP (su filtro `numberLimit`): sin
/// ceros sobrantes, nunca con una cantidad fija de decimales. Usado en
/// los campos que su plantilla imprime con `n_format_limit` (o sin
/// filtro alguno, que en PHP tiene el mismo efecto: el valor nativo tal
/// cual, sin forzar un formato) -- a diferencia de `money()`, que es para
/// los campos que SIEMPRE usan `n_format` (2 decimales fijos).
pub(crate) fn natural(v: Decimal) -> String {
    v.normalize().to_string()
}

/// Igual que `natural`, pero redondeando primero si el valor trae mas
/// decimales de los que admite el campo (`numberLimit($number, $decimals)`
/// en PHP: solo aplica `number_format` -2 decimales fijos- si hiciera
/// falta recortar; si no, deja el numero tal cual, sin ceros de relleno).
pub(crate) fn natural_limited(v: Decimal, max_decimals: u32) -> String {
    let normalized = v.normalize();
    if normalized.scale() > max_decimals {
        natural(normalized.round_dp_with_strategy(max_decimals, rust_decimal::RoundingStrategy::MidpointAwayFromZero))
    } else {
        normalized.to_string()
    }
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

impl Invoice {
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
            t.isc_base += line.isc.as_ref().map(|i| parse_decimal(&i.base_amount)).unwrap_or(Decimal::ZERO);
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

    /// Descuento global neto (catalogo 53, solo "02"): devuelve
    /// `(netGravado, netIgv, descuento, baseGravadaBruta)`. Si no hay
    /// descuento declarado, `netGravado`/`netIgv` son iguales a los
    /// brutos de `totals` y `descuento` es 0 -- mismo criterio que el
    /// mapeador de totales equivalente en apis.admin: el descuento global
    /// SOLO reduce la base e IGV GRAVADOS (Exonerado/Inafecto no tienen
    /// base IGV que descontar), y cada linea individual conserva su propio
    /// IGV bruto (solo el agregado del documento cambia).
    fn net_gravado_and_igv(&self, totals: &HeaderTotals) -> (Decimal, Decimal, Decimal) {
        let discount = self
            .global_discount_amount
            .as_deref()
            .map(parse_decimal)
            .unwrap_or(Decimal::ZERO);
        if discount <= Decimal::ZERO {
            return (totals.gravado, totals.igv, Decimal::ZERO);
        }
        let net_gravado = totals.gravado - discount;
        let net_igv = if totals.gravado.is_zero() {
            Decimal::ZERO
        } else {
            totals.igv * (net_gravado / totals.gravado)
        };
        (net_gravado, net_igv, discount)
    }

    /// Serializa el comprobante a UBL 2.1, con un `<ext:ExtensionContent></ext:ExtensionContent>`
    /// vacio listo para `crate::xmldsig::sign_ubl`. `Err(InvalidAmount)` si
    /// algun campo de monto/cantidad que paso el caller no es un decimal
    /// valido -- se valida todo ANTES de escribir una sola linea de XML.
    pub fn to_xml(&self) -> Result<String, InvalidAmount> {
        for line in &self.lines {
            line.validate_amounts()?;
        }
        if let Some(discount) = &self.global_discount_amount {
            validate_decimal("global_discount_amount", discount)?;
        }
        if let Some(detraction) = &self.detraction {
            validate_decimal("detraction.amount", &detraction.amount)?;
        }
        if let Some(perception) = &self.perception {
            validate_decimal("perception.amount", &perception.amount)?;
            validate_decimal("perception.base_amount", &perception.base_amount)?;
        }
        if let PaymentTerm::Credit(installments) = &self.payment_term {
            for installment in installments {
                validate_decimal("payment_term.installment.amount", &installment.amount)?;
            }
        }

        let totals = self.header_totals();
        let (net_gravado, net_igv, global_discount) = self.net_gravado_and_igv(&totals);
        let valor_venta = net_gravado + totals.exonerado + totals.inafecto;
        let total_impuestos = net_igv + totals.icbper + totals.isc;
        let total_venta = valor_venta + total_impuestos;

        // Leyenda SUNAT (catalogo 52): "1002" si hay items gratuitos,
        // si no "2006" si hay detraccion -- nunca ambas (fuera de
        // alcance, igual que en apis.admin).
        let legend = if !totals.gratuitas.is_zero() {
            Some(("1002", "TRANSFERENCIA GRATUITA DE UN BIEN Y/O SERVICIO PRESTADO GRATUITAMENTE"))
        } else if self.detraction.is_some() {
            Some(("2006", "OPERACIÓN SUJETA A DETRACCIÓN"))
        } else {
            None
        };

        let mut out = String::new();
        let _ = write!(
            out,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<Invoice xmlns="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2" xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2" xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2" xmlns:ext="urn:oasis:names:specification:ubl:schema:xsd:CommonExtensionComponents-2">
<ext:UBLExtensions><ext:UBLExtension><ext:ExtensionContent></ext:ExtensionContent></ext:UBLExtension></ext:UBLExtensions>
<cbc:UBLVersionID>2.1</cbc:UBLVersionID>
<cbc:CustomizationID>2.0</cbc:CustomizationID>
<cbc:ID>{serie}-{numero}</cbc:ID>
<cbc:IssueDate>{issue_date}</cbc:IssueDate>
<cbc:IssueTime>{issue_time}</cbc:IssueTime>
<cbc:InvoiceTypeCode listID="{operation_type_code}">{document_type_code}</cbc:InvoiceTypeCode>
"#,
            serie = esc(&self.serie),
            numero = esc(&self.numero),
            issue_date = esc(&self.issue_date),
            issue_time = esc(&self.issue_time),
            document_type_code = esc(&self.document_type_code),
            // Catalogo SUNAT 51 (tipo de operacion): recibido del caller
            // (ver docblock de `Invoice::operation_type_code`), esta
            // libreria ya no lo infiere de `detraction`/`perception` --
            // antes se fijaba "1001"/"2001"/"0101" aqui mismo, pero eso le
            // impedia al caller declarar cualquier otro codigo del
            // catalogo 51 (p.ej. exportacion) sin tocar esta libreria.
            operation_type_code = esc(&self.operation_type_code),
        );

        if let Some((code, description)) = legend {
            let _ = writeln!(out, r#"<cbc:Note languageLocaleID="{code}"><![CDATA[{description}]]></cbc:Note>"#);
        }

        let _ = write!(
            out,
            r#"<cbc:DocumentCurrencyCode>{currency_code}</cbc:DocumentCurrencyCode>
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
            currency_code = esc(&self.currency_code),
            ruc = esc(&self.issuer.ruc),
            // Dentro de CDATA el texto va tal cual (sin escapar `&`/`<`/`>`):
            // el parser XML no vuelve a desescapar lo que hay ahi dentro, y
            // la referencia PHP tampoco escapa nada en este contexto (usa
            // `|raw` en su plantilla). Escaparlo aqui producia doble escape real
            // (`CLIENTE & ASOCIADOS` llegaba a SUNAT como
            // `CLIENTE &amp; ASOCIADOS` literal).
            razon_social = &self.issuer.razon_social,
        );

        // cac:PartyName (nombre comercial): antes de PartyLegalEntity,
        // omitido si no hay nombre comercial -- igual que
        // `{% if emp.nombreComercial %}` en invoice2.1.xml.twig.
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

        // cac:Contact: solo si hay telefono o correo, igual que
        // `{% if emp.email or emp.telephone %}`.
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

        // cac:RegistrationAddress del cliente: solo si vino, igual que
        // `{% if client.address %}` -- mas simple que la del emisor (sin
        // provincia/departamento/distrito).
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

        // cac:PaymentMeans* debe preceder a TODO cac:PaymentTerms* en la
        // secuencia UBL2 (confirmado contra un rechazo real de SUNAT
        // beta, XSD cvc-particle, al intercalar PaymentMeans despues de
        // un PaymentTerms ya emitido): por eso el PaymentMeans de
        // Detraccion se emite antes que el PaymentTerms "Contado", igual
        // que el orden real de invoice2.1.xml.twig.
        if let Some(detraction) = &self.detraction {
            let _ = write!(
                out,
                r#"<cac:PaymentMeans>
<cbc:ID>Detraccion</cbc:ID>
<cbc:PaymentMeansCode>{payment_method_code}</cbc:PaymentMeansCode>
<cac:PayeeFinancialAccount><cbc:ID>{bank_account}</cbc:ID></cac:PayeeFinancialAccount>
</cac:PaymentMeans>
"#,
                payment_method_code = esc(&detraction.payment_method_code),
                bank_account = esc(&detraction.bank_account),
            );
        }

        if let Some(detraction) = &self.detraction {
            let _ = write!(
                out,
                r#"<cac:PaymentTerms>
<cbc:ID>Detraccion</cbc:ID>
<cbc:PaymentMeansID>{code}</cbc:PaymentMeansID>
<cbc:PaymentPercent>{percent}</cbc:PaymentPercent>
<cbc:Amount currencyID="PEN">{amount}</cbc:Amount>
</cac:PaymentTerms>
"#,
                code = esc(&detraction.code),
                percent = esc(&detraction.percent),
                amount = money(parse_decimal(&detraction.amount)),
            );
        }

        if let Some(perception) = &self.perception {
            let mto_total = total_venta + parse_decimal(&perception.amount);
            let _ = write!(
                out,
                r#"<cac:PaymentTerms>
<cbc:ID>Percepcion</cbc:ID>
<cbc:Amount currencyID="PEN">{mto_total}</cbc:Amount>
</cac:PaymentTerms>
"#,
                mto_total = money(mto_total),
            );
        }

        match &self.payment_term {
            PaymentTerm::Cash => {
                out.push_str("<cac:PaymentTerms>\n<cbc:ID>FormaPago</cbc:ID>\n<cbc:PaymentMeansID>Contado</cbc:PaymentMeansID>\n</cac:PaymentTerms>\n");
            }
            PaymentTerm::Credit(installments) => {
                let _ = write!(
                    out,
                    r#"<cac:PaymentTerms>
<cbc:ID>FormaPago</cbc:ID>
<cbc:PaymentMeansID>Credito</cbc:PaymentMeansID>
<cbc:Amount currencyID="{currency_code}">{total_venta}</cbc:Amount>
</cac:PaymentTerms>
"#,
                    currency_code = esc(&self.currency_code),
                    total_venta = money(total_venta),
                );
                for (idx, installment) in installments.iter().enumerate() {
                    let _ = write!(
                        out,
                        r#"<cac:PaymentTerms>
<cbc:ID>FormaPago</cbc:ID>
<cbc:PaymentMeansID>Cuota{idx:03}</cbc:PaymentMeansID>
<cbc:Amount currencyID="{currency_code}">{amount}</cbc:Amount>
<cbc:PaymentDueDate>{due_date}</cbc:PaymentDueDate>
</cac:PaymentTerms>
"#,
                        idx = idx + 1,
                        currency_code = esc(&self.currency_code),
                        amount = money(parse_decimal(&installment.amount)),
                        due_date = esc(&installment.due_date),
                    );
                }
            }
        }

if global_discount > Decimal::ZERO {
            // Invariante validada por `ElectronicDocumentTaxValidator::
            // assertGlobalDiscountValid()` en apis.admin: todo
            // `global_discount_amount` positivo debe venir acompanado de
            // su codigo (catalogo 53). Si el caller rompe esa invariante,
            // se omite el AllowanceCharge en vez de abortar el documento
            // completo.
            let factor = if totals.gravado > Decimal::ZERO { global_discount / totals.gravado } else { Decimal::ZERO };
            if let Some(code) = self.global_discount_code.as_deref() {
            let _ = write!(
                out,
                r#"<cac:AllowanceCharge>
<cbc:ChargeIndicator>false</cbc:ChargeIndicator>
<cbc:AllowanceChargeReasonCode>{code}</cbc:AllowanceChargeReasonCode>
<cbc:MultiplierFactorNumeric>{factor}</cbc:MultiplierFactorNumeric>
<cbc:Amount currencyID="{currency_code}">{amount}</cbc:Amount>
<cbc:BaseAmount currencyID="{currency_code}">{base}</cbc:BaseAmount>
</cac:AllowanceCharge>
"#,
                code = esc(code),
                factor = natural_limited(factor, 5),
                amount = money(global_discount),
                base = money(totals.gravado),
                currency_code = esc(&self.currency_code),
            );
            }
        }

        if let Some(perception) = &self.perception {
            let _ = write!(
                out,
                r#"<cac:AllowanceCharge>
<cbc:ChargeIndicator>true</cbc:ChargeIndicator>
<cbc:AllowanceChargeReasonCode>{code}</cbc:AllowanceChargeReasonCode>
<cbc:MultiplierFactorNumeric>{percent}</cbc:MultiplierFactorNumeric>
<cbc:Amount currencyID="PEN">{amount}</cbc:Amount>
<cbc:BaseAmount currencyID="PEN">{base_amount}</cbc:BaseAmount>
</cac:AllowanceCharge>
"#,
                code = esc(&perception.code),
                percent = esc(&perception.percent),
                amount = money(parse_decimal(&perception.amount)),
                base_amount = money(parse_decimal(&perception.base_amount)),
            );
        }

        let _ = write!(
            out,
            r#"<cac:TaxTotal>
<cbc:TaxAmount currencyID="{currency_code}">{total_impuestos}</cbc:TaxAmount>
"#,
            currency_code = esc(&self.currency_code),
            total_impuestos = money(total_impuestos),
        );
        if !totals.isc.is_zero() {
            let _ = write!(
                out,
                r#"<cac:TaxSubtotal>
<cbc:TaxableAmount currencyID="{currency_code}">{isc_base}</cbc:TaxableAmount>
<cbc:TaxAmount currencyID="{currency_code}">{isc}</cbc:TaxAmount>
<cac:TaxCategory><cac:TaxScheme><cbc:ID>2000</cbc:ID><cbc:Name>ISC</cbc:Name><cbc:TaxTypeCode>EXC</cbc:TaxTypeCode></cac:TaxScheme></cac:TaxCategory>
</cac:TaxSubtotal>
"#,
                currency_code = esc(&self.currency_code),
                isc_base = money(totals.isc_base),
                isc = money(totals.isc),
            );
        }

        let currency_code = esc(&self.currency_code);
        // `tax` recibe ya formateado: Inafecto/Exonerado declaran un "0"
        // literal (sin decimales), no `money()` -- igual que
        // `invoice2.1.xml.twig`, donde esas dos categorias escriben
        // `<cbc:TaxAmount>0</cbc:TaxAmount>` a mano en vez de pasar por
        // `n_format` (su IGV es siempre cero por definicion, nunca se
        // calcula).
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
        if !net_gravado.is_zero() {
            out.push_str(&tax_subtotal(net_gravado, &money(net_igv), "1000", "IGV", "VAT"));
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

        let _ = write!(
            out,
            r#"</cac:TaxTotal>
<cac:LegalMonetaryTotal>
<cbc:LineExtensionAmount currencyID="{currency_code}">{valor_venta}</cbc:LineExtensionAmount>
<cbc:TaxInclusiveAmount currencyID="{currency_code}">{total_venta}</cbc:TaxInclusiveAmount>
<cbc:PayableAmount currencyID="{currency_code}">{total_venta}</cbc:PayableAmount>
</cac:LegalMonetaryTotal>
"#,
            valor_venta = money(valor_venta),
            total_venta = money(total_venta),
        );

        for (i, line) in self.lines.iter().enumerate() {
            let affectation = line.affectation();
            let (scheme_id, scheme_name, scheme_code) =
                TaxAffectation::tax_scheme_for_code(&line.tax_exemption_reason_code);
            let igv_amount = line.igv_amount();
            // En una operacion gratuita, tanto el LineExtensionAmount de
            // la linea como su propio TaxSubtotal declaran la base e IGV
            // REFERENCIALES (no los reales, que son cero): confirmado
            // contra un rechazo real de SUNAT beta (soap-env:Client.3224/
            // 3272, ver el mapeador de detalle equivalente en apis.admin)
            // que exige esa misma asimetria -el total del
            // encabezado si usa el valor real (0) para LineExtensionAmount
            // agregado, via el bucket separado mtoOperGratuitas-.
            let (line_value, tax_taxable_amount, tax_amount) = if affectation.is_gratuitous() {
                (line.reference_line_value(), line.reference_line_value(), line.reference_igv_amount())
            } else {
                // La base del IGV (tax_taxable_amount) incluye el ISC de
                // la misma linea (ver `igv_taxable_base()`); el
                // LineExtensionAmount (line_value) NO lo incluye -- son
                // campos distintos en UBL, confirmado via la rejection de
                // SUNAT que motivo este metodo.
                (line.line_value(), line.igv_taxable_base(), igv_amount)
            };

            // PricingReference: tipo 01 (precio unitario con IGV) para
            // operaciones onerosas, tipo 02 (valor referencial de mercado)
            // para gratuitas -- nunca ambos a la vez, igual que la
            // plantilla de la referencia PHP (`{% if detail.mtoValorGratuito %}...{% else %}...`).
            // Invariante validada por `ElectronicDocumentTaxValidator` en
            // apis.admin: toda linea gratuita trae `reference_unit_value`
            // (mutuamente excluyente con `unit_value` oneroso). Si el
            // caller rompe esa invariante, se usa "0.00" en vez de
            // abortar el documento completo.
            let icbper = line.icbper();
            let pricing_reference = if affectation.is_gratuitous() {
                // Mismo filtro que la referencia PHP (`n_format_limit(10)`): el
                // valor del caller tal cual, salvo que traiga mas
                // decimales de los que admite el campo.
                let reference_unit_value = natural_limited(
                    parse_decimal(line.reference_unit_value.as_deref().unwrap_or("0.00")),
                    10,
                );
                format!(
                    r#"<cac:AlternativeConditionPrice><cbc:PriceAmount currencyID="{currency_code}">{v}</cbc:PriceAmount><cbc:PriceTypeCode>02</cbc:PriceTypeCode></cac:AlternativeConditionPrice>"#,
                    v = reference_unit_value,
                )
            } else {
                // Precio unitario CON IGV, derivado del total de la linea
                // (valor neto ya descontado + ISC + IGV + ICBPER) dividido
                // entre la cantidad -- no `unit_value * (1 + igv%)`, que
                // ignora un posible descuento por item y SUNAT rechaza
                // (fault 3270, "el precio unitario... difiere de los
                // calculos"). Redondeado a 6 decimales y formateado sin
                // ceros sobrantes, igual que la referencia PHP
                // (`mtoPrecioUnitario|n_format_limit(10)`: ese valor ya
                // viene limitado a 6 decimales desde antes de llegar al
                // XML, por eso el limite de 10 del filtro nunca llega a
                // recortarlo).
                let quantity = parse_decimal(&line.quantity);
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
                r#"<cac:InvoiceLine>
<cbc:ID>{id}</cbc:ID>
<cbc:InvoicedQuantity unitCode="{unit_code}">{quantity}</cbc:InvoicedQuantity>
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

            // Invariante validada por `ElectronicDocumentTaxValidator` en
            // apis.admin: todo `discount_amount` positivo trae su
            // `discount_code` (catalogo 53). Si el caller rompe esa
            // invariante, se omite el AllowanceCharge en vez de abortar
            // el documento completo.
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
                    // A nivel de linea, la referencia PHP escribe
                    // `cargo.monto`/`cargo.montoBase` SIN pasar por
                    // `n_format` (a
                    // diferencia del AllowanceCharge del encabezado, que
                    // si lo usa): el valor nativo tal cual, sin forzar 2
                    // decimales.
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
                    isc_base = money(parse_decimal(&isc_line.base_amount)),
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
</cac:InvoiceLine>
"#,
                unit_value = esc(&line.unit_value),
            );
        }

        out.push_str("</Invoice>\n");
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `round_dp` (el default de `rust_decimal`) redondea empates al par
    /// mas cercano ("redondeo bancario": 0.125 -> 0.12), pero SUNAT y la
    /// referencia PHP redondean los empates siempre hacia arriba en
    /// magnitud (0.125 -> 0.13). `money` debe usar esa segunda estrategia.
    #[test]
    fn money_rounds_midpoints_away_from_zero_not_to_even() {
        assert_eq!(money("0.125".parse().unwrap()), "0.13");
        assert_eq!(money("0.135".parse().unwrap()), "0.14");
        assert_eq!(money("1.005".parse().unwrap()), "1.01");
        // No deberia redondear de mas donde no hay empate.
        assert_eq!(money("0.124".parse().unwrap()), "0.12");
        assert_eq!(money("100".parse().unwrap()), "100.00");
    }

    /// Un monto invalido ya no se convierte en cero en silencio: debe
    /// rechazar el comprobante completo con un error claro (ver
    /// `InvalidAmount`), antes de escribir una sola linea de XML.
    #[test]
    fn to_xml_rejects_an_invalid_amount_instead_of_treating_it_as_zero() {
        let invoice = Invoice {
            document_type_code: "01".to_string(),
            serie: "F001".to_string(),
            numero: "1".to_string(),
            issue_date: "2026-12-20".to_string(),
            issue_time: "10:00:00".to_string(),
            currency_code: "PEN".to_string(),
            operation_type_code: "0101".to_string(),
            issuer: Issuer {
                ruc: "20000000001".to_string(),
                razon_social: "EMPRESA".to_string(),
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
                num_doc: "20000000002".to_string(),
                razon_social: "CLIENTE".to_string(),
                address: None,
            },
            lines: vec![InvoiceLine {
                description: "ITEM".to_string(),
                unit_code: "NIU".to_string(),
                quantity: "1".to_string(),
                tax_exemption_reason_code: "10".to_string(),
                igv_percent: "18.00".to_string(),
                // Monto invalido a proposito.
                unit_value: "no-es-un-numero".to_string(),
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
        };

        let err = invoice.to_xml().expect_err("un unit_value invalido debe rechazarse, no convertirse en 0.00");
        assert_eq!(err.field, "unit_value");
        assert_eq!(err.value, "no-es-un-numero");
    }
}
