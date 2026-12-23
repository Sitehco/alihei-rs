//! Catalogos SUNAT (Anexo N.° 8, "AnexosIyII_Formato1.2.xlsx" -- la misma
//! fuente oficial que usa `database/seeders/SunatCatalogSeeder.php` en
//! apis.admin, leida directamente del Excel para esta libreria). Cada
//! catalogo expone un arreglo `(codigo, descripcion)` y un `is_valid`.
//!
//! Solo se incluyen los catalogos que el resto de esta libreria usa
//! directamente (tipo de documento, tipo de documento de identidad,
//! motivo de Nota, modalidad/motivo de traslado, tipo de operacion,
//! cargos/descuentos, bienes sujetos a detraccion, medio de pago). El
//! catalogo 02 (monedas, por referencia externa ISO 4217) y el 03
//! (unidades de medida, por referencia externa UN/ECE Recomendacion 20)
//! quedan fuera: el Excel oficial no trae esos codigos como pares
//! codigo/descripcion propios, son listas externas de miles de entradas
//! que apis.admin importa aparte (`UnitOfMeasureCatalogImporter`) -- no
//! hay una lista SUNAT propia que reproducir aqui.

macro_rules! catalog {
    ($name:ident, $valid_fn:ident, $(($code:expr, $desc:expr)),+ $(,)?) => {
        pub const $name: &[(&str, &str)] = &[$(($code, $desc)),+];

        pub fn $valid_fn(code: &str) -> bool {
            $name.iter().any(|(c, _)| *c == code)
        }
    };
}

catalog!(
    DOCUMENT_TYPES, is_valid_document_type,
    ("01", "Factura"),
    ("03", "Boleta de venta"),
    ("07", "Nota de credito"),
    ("08", "Nota de debito"),
    ("09", "Guia de remision remitente"),
    ("20", "Comprobante de retencion"),
    ("40", "Comprobante de Percepcion"),
);

catalog!(
    IDENTITY_DOCUMENT_TYPES, is_valid_identity_document_type,
    ("0", "Doc.Trib.No.Dom.Sin.RUC"),
    ("1", "Documento Nacional de Identidad"),
    ("4", "Carnet de extranjeria"),
    ("6", "Registro Unico de Contribuyentes"),
    ("7", "Pasaporte"),
    ("A", "Cedula Diplomatica de identidad"),
    ("B", "Doc.Ident.Pais.Residencia-No.D"),
    ("C", "Tax Identification Number - TIN"),
    ("D", "Identification Number - IN"),
    ("E", "TAM - Tarjeta Andina de Migracion"),
);

catalog!(
    CREDIT_NOTE_REASONS, is_valid_credit_note_reason,
    ("01", "Anulacion de la operacion"),
    ("02", "Anulacion por error en el RUC"),
    ("03", "Correccion por error en la descripcion"),
    ("04", "Descuento global"),
    ("05", "Descuento por item"),
    ("06", "Devolucion total"),
    ("07", "Devolucion por item"),
    ("08", "Bonificacion"),
    ("09", "Disminucion en el valor"),
    ("10", "Otros conceptos"),
    ("11", "Ajustes de operaciones de exportacion"),
    ("12", "Ajustes afectos al IVAP"),
);

catalog!(
    DEBIT_NOTE_REASONS, is_valid_debit_note_reason,
    ("01", "Intereses por mora"),
    ("02", "Aumento en el valor"),
    ("03", "Penalidades / otros conceptos"),
    ("11", "Ajustes de operaciones de exportacion"),
    ("12", "Ajustes afectos al IVAP"),
);

catalog!(
    ISC_SYSTEM_TYPES, is_valid_isc_system_type,
    ("01", "Sistema al valor (Apendice IV, lit. A - T.U.O IGV e ISC)"),
    ("02", "Aplicacion del Monto Fijo (Apendice IV, lit. B - T.U.O IGV e ISC)"),
    ("03", "Sistema de Precios de Venta al Publico (Apendice IV, lit. C - T.U.O IGV e ISC)"),
);

catalog!(
    TRANSPORT_MODES, is_valid_transport_mode,
    ("01", "Transporte publico"),
    ("02", "Transporte privado"),
);

catalog!(
    TRANSFER_REASONS, is_valid_transfer_reason,
    ("01", "Venta"),
    ("02", "Compra"),
    ("04", "Traslado entre establecimientos de la misma empresa"),
    ("08", "Importacion"),
    ("09", "Exportacion"),
    ("13", "Otros"),
    ("14", "Venta sujeta a confirmacion del comprador"),
    ("18", "Traslado emisor itinerante CP"),
    ("19", "Traslado a zona primaria"),
);

catalog!(
    OPERATION_TYPES, is_valid_operation_type,
    ("0101", "Venta interna"),
    ("0102", "Venta Interna - Anticipos"),
    ("0103", "Venta Interna - Deduccion de Anticipos"),
    ("0104", "Venta interna - Itinerante"),
    ("0110", "Venta Interna - Sustenta Traslado de Mercaderia - Remitente"),
    ("0111", "Venta Interna - Sustenta Traslado de Mercaderia - Transportista"),
    ("0112", "Venta Interna - Sustenta Gastos Deducibles Persona Natural"),
    ("0113", "Venta Interna-NRUS"),
    ("0120", "Venta Interna - Sujeta al IVAP"),
    ("0121", "Venta Interna - Sujeta al FISE"),
    ("0122", "Venta Interna - Sujeta a Otros Impuestos"),
    ("0130", "Venta Interna - Realizadas al Estado"),
    ("0200", "Exportacion de Bienes"),
    ("0201", "Exportacion de Servicios - Prestacion servicios realizados integramente en el pais"),
    ("0202", "Exportacion de Servicios - Prestacion de servicios de hospedaje No Domiciliado"),
    ("0203", "Exportacion de Servicios - Transporte de navieras"),
    ("0204", "Exportacion de Servicios - Servicios a naves y aeronaves de bandera extranjera"),
    ("0205", "Exportacion de Servicios - Servicios que conformen un Paquete Turistico"),
    ("0206", "Exportacion de Servicios - Servicios complementarios al transporte de carga"),
    ("0207", "Exportacion de Servicios - Suministro de energia electrica a favor de sujetos domiciliados en ZED"),
    ("0208", "Exportacion de Servicios - Prestacion servicios realizados parcialmente en el extranjero"),
    ("0301", "Operaciones con Carta de porte aereo (emitidas en el ambito nacional)"),
    ("0302", "Operaciones de Transporte ferroviario de pasajeros"),
    ("0303", "Operaciones de Pago de regalia petrolera"),
    ("0401", "Ventas no domiciliados que no califican como exportacion"),
    ("1001", "Operacion Sujeta a Detraccion"),
    ("1002", "Operacion Sujeta a Detraccion - Recursos Hidrobiologicos"),
    ("1003", "Operacion Sujeta a Detraccion - Servicios de Transporte Pasajeros"),
    ("1004", "Operacion Sujeta a Detraccion - Servicios de Transporte Carga"),
    ("2001", "Operacion Sujeta a Percepcion"),
);

catalog!(
    CHARGE_DISCOUNT_CODES, is_valid_charge_discount_code,
    ("00", "Descuentos que afectan la base imponible del IGV/IVAP"),
    ("01", "Descuentos que no afectan la base imponible del IGV/IVAP"),
    ("02", "Descuentos globales que afectan la base imponible del IGV/IVAP"),
    ("03", "Descuentos globales que no afectan la base imponible del IGV/IVAP"),
    ("04", "Descuentos globales por anticipos gravados que afectan la base imponible del IGV/IVAP"),
    ("05", "Descuentos globales por anticipos exonerados"),
    ("06", "Descuentos globales por anticipos inafectos"),
    ("45", "FISE"),
    ("46", "Recargo al consumo y/o propinas"),
    ("47", "Cargos que afectan la base imponible del IGV/IVAP"),
    ("48", "Cargos que no afectan la base imponible del IGV/IVAP"),
    ("49", "Cargos globales que afectan la base imponible del IGV/IVAP"),
    ("50", "Cargos globales que no afectan la base imponible del IGV/IVAP"),
    ("51", "Percepcion venta interna"),
    ("52", "Percepcion a la adquisicion de combustible"),
    ("53", "Percepcion realizada al agente de percepcion con tasa especial"),
);

catalog!(
    DETRACTION_GOODS_SERVICES, is_valid_detraction_good_or_service,
    ("001", "Azucar y melaza de cana"),
    ("002", "Arroz"),
    ("003", "Alcohol etilico"),
    ("004", "Recursos hidrobiologicos"),
    ("005", "Maiz amarillo duro"),
    ("007", "Cana de azucar"),
    ("008", "Madera"),
    ("009", "Arena y piedra"),
    ("010", "Residuos, subproductos, desechos, recortes y desperdicios"),
    ("011", "Bienes gravados con el IGV, o renuncia a la exoneracion"),
    ("012", "Intermediacion laboral y tercerizacion"),
    ("013", "Animales vivos"),
    ("014", "Carnes y despojos comestibles"),
    ("015", "Abonos, cueros y pieles de origen animal"),
    ("016", "Aceite de pescado"),
    ("017", "Harina, polvo y \"pellets\" de pescado, crustaceos, moluscos y demas invertebrados acuaticos"),
    ("019", "Arrendamiento de bienes muebles"),
    ("020", "Mantenimiento y reparacion de bienes muebles"),
    ("021", "Movimiento de carga"),
    ("022", "Otros servicios empresariales"),
    ("024", "Comision mercantil"),
    ("025", "Fabricacion de bienes por encargo"),
    ("026", "Servicio de transporte de personas"),
    ("027", "Servicio de transporte de carga"),
    ("028", "Transporte de pasajeros"),
    ("030", "Contratos de construccion"),
    ("031", "Oro gravado con el IGV"),
    ("034", "Minerales metalicos no auriferos"),
    ("035", "Bienes exonerados del IGV"),
    ("036", "Oro y demas minerales metalicos exonerados del IGV"),
    ("037", "Demas servicios gravados con el IGV"),
    ("039", "Minerales no metalicos"),
    ("040", "Bien inmueble gravado con IGV"),
);

catalog!(
    PAYMENT_METHODS, is_valid_payment_method,
    ("001", "Deposito en cuenta"),
    ("002", "Giro"),
    ("003", "Transferencia de fondos"),
    ("004", "Orden de pago"),
    ("005", "Tarjeta de debito"),
    ("006", "Tarjeta de credito emitida en el pais por una empresa del sistema financiero"),
    ("007", "Cheques no negociables/intransferibles/no a la orden"),
    ("008", "Efectivo, por operaciones en las que no existe obligacion de utilizar medio de pago"),
    ("009", "Efectivo, en los demas casos"),
    ("010", "Medios de pago usados en comercio exterior"),
    ("011", "Documentos emitidos por EDPYME y cooperativas de ahorro y credito no autorizadas a captar depositos"),
    ("012", "Tarjeta de credito no perteneciente al sistema financiero"),
    ("013", "Tarjetas de credito emitidas en el exterior por empresas bancarias o financieras no domiciliadas"),
    ("101", "Transferencias - Comercio exterior"),
    ("102", "Cheques bancarios - Comercio exterior"),
    ("103", "Orden de pago simple - Comercio exterior"),
    ("104", "Orden de pago documentario - Comercio exterior"),
    ("105", "Remesa simple - Comercio exterior"),
    ("106", "Remesa documentaria - Comercio exterior"),
    ("107", "Carta de credito simple - Comercio exterior"),
    ("108", "Carta de credito documentario - Comercio exterior"),
    ("999", "Otros medios de pago"),
);
