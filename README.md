# alihei-rs

Facturacion electronica SUNAT (Peru) en Rust.

## Estado

Prototipo con el flujo minimo completo probado de punta a punta: construir
una Factura (UBL 2.1), firmarla (XML-DSig enveloped, compatible byte a byte
con la referencia PHP usada para validar esta libreria), enviarla por SOAP a
SUNAT y leer el CDR de respuesta. Probado en vivo contra el ambiente BETA
real de SUNAT con las credenciales publicas de pruebas (MODDATOS, RUC
20000000001): la factura de prueba fue **aceptada** (`ResponseCode 0`).

Cubre Factura/Boleta con operaciones Gravadas, Exoneradas, Inafectas y
Gratuitas (catalogo SUNAT 07), pago de contado, ICBPER, descuento global
(catalogo 53, solo "02") y Detraccion (catalogo 54). Probado en vivo: una
factura que mezcla las 4 categorias IGV en un solo envio, ICBPER+descuento
global en otro, y Detraccion en otro mas -- las tres aceptadas
(`ResponseCode 0`).

Notas de Credito y Debito (tipo 07/08) ya tambien soportadas, reusando la
misma clasificacion tributaria e ICBPER (sin descuento global/Detraccion:
el modelo de Nota de esa referencia PHP no los declara). Probado en vivo: Factura
emitida y anulada con una Nota de Credito en el mismo envio, ambas
aceptadas.

Guia de Remision Remitente (tipo 09) ya tambien soportada: construccion y
firma probadas, pero **no el envio real** -- SUNAT retiro por completo el
webservice SOAP para Guia de Remision (se confirmo en vivo contra
`soap::GRE_BETA_ENDPOINT`: rechazo 1085, "Debe enviar las guias de
remision por el nuevo sistema de recepcion de guias electronicas",
cualquiera sea el formato UBL usado). Enviarla de verdad requiere la API
REST de GRE 2.0 de SUNAT (OAuth2 + JSON) -- implementada en
`src/gre_rest.rs`, ver mas abajo.

`getStatus` (consulta de ticket) tambien soportado. Resumen Diario de
Boletas y Comunicacion de Baja (`sendSummary`, operacion asincrona:
devuelve un ticket, no un CDR inmediato) tambien implementados, probados
en vivo de punta a punta: envio + polling real via `getStatus` hasta
obtener el CDR -- ambos aceptados.

Descuento por item (catalogo 53, codigo "00") tambien soportado, ademas
del global: reduce la base del IGV de esa linea especifica. Probado en
vivo junto con ICBPER y descuento global en el mismo envio: aceptado.

`src/catalogs.rs` valida los catalogos SUNAT que el resto de la libreria
usa directamente (tipo de documento, tipo de documento de identidad,
motivo de Nota, modalidad/motivo de traslado, tipo de operacion,
cargos/descuentos, bienes sujetos a detraccion, medio de pago), leidos
del Excel oficial de SUNAT (Anexo N.° 8) -- la misma fuente que usa
`apis.admin`.

`sendPack` (envio de varios comprobantes en un solo .zip asincrono)
tambien implementado segun el WSDL -- la referencia PHP que el resto de
esta libreria porta no trae un cliente propio para esta operacion, solo
la declara. Se corrigio en vivo un primer rechazo de
nombre de archivo (fault 0151: el codigo de documento debe ser uno
valido del catalogo 01, no un valor arbitrario), pero el backend de
`sendPack` de SUNAT BETA devuelve consistentemente un fault de SERVIDOR
(0130, "no se pudo obtener el ticket de proceso... failed to establish a
backside connection"): el envoltorio SOAP llega correctamente al
servicio, pero no se pudo demostrar una aceptacion real end-to-end
porque ese backend especifico parece no estar operativo en BETA ahora
mismo.

API REST de GRE 2.0 (`src/gre_rest.rs`) implementada: token OAuth2
(`AUTH_HOST`), envio (`send`) y consulta de ticket (`consultar_envio`)
contra `CPE_HOST`. El manual oficial de SUNAT no se pudo leer (403,
bloqueo anti-bot), asi que esto replica en cambio un cliente real que
esa referencia PHP si trae para este contrato (generado por OpenAPI
Generator desde el OpenAPI oficial de SUNAT, instalado en apis.admin)
-- URLs, nombres de campo JSON y el ejemplo de uso exactos, no
inventados. Probado en vivo contra el
endpoint de token real: confirmado que existe y responde con el error
OAuth2 esperado. No se pudo probar un envio aceptado de punta a punta:
a diferencia de `MODDATOS`/`moddatos` (credenciales SOL publicas), esta
API exige ademas un `client_id`/`client_secret` propios de un RUC real
(menu SOL, "Credenciales de API SUNAT"), que no existen como equivalente
publico de pruebas.

ISC (catalogo 08, Impuesto Selectivo al Consumo) y Percepcion (catalogo
53, codigos 51/52/53) tambien soportados en Factura/Boleta (ISC tambien
en Nota). Ninguno de los dos se calcula: quien llama ya trae los montos
calculados, igual que ICBPER/Detraccion. La base del IGV de una linea
con ISC se ajusta para incluirlo (confirmado contra un rechazo real de
SUNAT, fault 3272). Probado en vivo: una factura con ISC sola fue
**aceptada** (`ResponseCode 0`). Percepcion, en cambio, no se pudo
probar aceptada: SUNAT valida el monto contra una formula de redondeo
del regimen que no se pudo reproducir (fault 2798, "El Monto de
percepcion no tiene el valor correcto"; se probo tanto el valor
redondeado como el truncado) -- la estructura XML si es correcta (SUNAT
llega a evaluar el monto, no rechaza el formato).

Todos los montos (Factura/Boleta, Nota, Resumen, peso de Guia de
Remision) se calculan en decimal exacto (`rust_decimal`), no `f64`:
SUNAT valida con formulas exactas, y un error de redondeo de punto
flotante puede rechazar un comprobante matematicamente correcto (ya
paso en este proyecto, ver fault 3270/3272 mas arriba). El redondeo de
empates es "hacia arriba en magnitud" (0.125 -> 0.13), igual que SUNAT y
la referencia PHP -- NO el redondeo bancario (0.125 -> 0.12) que trae por
defecto `rust_decimal`. Un monto/cantidad que no sea un decimal valido
ya no se trata como cero en silencio: `to_xml()` devuelve
`Err(InvalidAmount)` con el campo y el valor exactos que fallaron,
antes de escribir una sola linea de XML.

El transporte HTTP de `src/soap.rs` y `src/gre_rest.rs` es async
(`reqwest` + `tokio`, en vez de `ureq` bloqueante): cada envio ya no
ocupa un hilo entero esperando la respuesta de SUNAT, pensando en un
eventual servicio que atienda muchos clientes a la vez sobre pocos
hilos reales. Esto es un cambio de API publica (toda funcion que hace
red paso a `async fn`): quien llama necesita un runtime async (p.ej.
`tokio`) corriendo -- aceptable pre-1.0. Probado en vivo con el cliente
nuevo (`check_gre_rest_endpoint`): mismo comportamiento que antes.

Paridad exacta con el XML que produce la referencia PHP en produccion
(`apis.admin`), verificada byte a byte contra el XML real generado por PHP
(fixtures de `apis-admin-rs`, otro proyecto que depende de esta libreria):
forma de pago al credito con cuotas (`PaymentTerms` + `CuotaNNN`, monto y
fecha), `PricingReference/PriceAmount` = `line_total / cantidad` a 6
decimales (incluido el ICBPER), tipo de operacion (`listID`) recibido tal
cual del caller (sin inferirlo), nombre comercial/telefono/correo del
emisor, codigo de producto (`SellersItemIdentification`) y direccion del
cliente, y el mismo formato numerico que esa referencia (sin ceros
sobrantes) en vez de un numero fijo de decimales en todos los campos.

Una segunda ronda de revision externa encontro ademas: doble escape dentro
de `CDATA` (razon social, destinatario, motivo de baja llegaban con
entidades HTML escapadas dos veces); el Resumen Diario le faltaban las
categorias Exoneradas/Inafectas (02/03) y sobraba un `cbc:Percent` que la
referencia PHP no emite ahi, mas un `cbc:Percent` que SI hacia falta y se
habia quitado por error en una correccion previa (sin el, SUNAT BETA
rechaza el resumen con el error 2992); la Guia de Remision tenia un
`LoadingTransportEvent` de mas y un `CompanyID` vacio de menos; el `Id` de
la firma usaba un valor propio (`AlaiheiRsSign`) en vez del que usa esa
referencia; y la API REST de GRE y el SOAP `sendBill` usaban nombres
`.zip`/`.xml` en minuscula donde el servicio real de SUNAT espera
mayuscula. Todo esto esta corregido y cubierto por pruebas (incluida la
lectura de CDRs, que ahora ignora mayusculas/minusculas en la extension
por si acaso).

`xmldsig::verify_signed_xml` (nuevo) verifica la firma XML-DSig de un
documento ya firmado (tipicamente un CDR de SUNAT) contra el certificado
que el propio documento trae en `ds:X509Certificate` -- sin asumir que fue
firmado con el mismo metodo que usa esta libreria para firmar (SHA-1/
RSA-SHA1/C14N inclusivo): lee del documento el `SignatureMethod`/
`DigestMethod`/`CanonicalizationMethod` que declara, con soporte real para
RSA-SHA1/256/512 y C14N tanto inclusivo como exclusivo (con y sin
comentarios, `src/c14n.rs`). En el ambiente BETA de SUNAT los CDR no vienen
firmados de verdad (traen el texto literal `Private key 'BetaPublicCert'
not up`), asi que esta verificacion solo tiene sentido en produccion.

Todavia NO incluye:
- Catalogo 02 (monedas) y 03 (unidades de medida): en el Excel oficial de
  SUNAT son referencias externas (ISO 4217, UN/ECE Recomendacion 20), no
  listas propias de SUNAT -- fuera de alcance de `catalogs.rs`.

## Modulos

- `src/c14n.rs`: Canonical XML 1.0 inclusivo (sin comentarios, el que usa
  esta libreria para firmar -- igual algoritmo que `DOMDocument::C14N()` de
  libxml2), mas una variante con comentarios y una implementacion aparte de
  Exclusive XML Canonicalization (con y sin comentarios), necesaria para
  verificar documentos que no firmo esta libreria (ver `verify_signed_xml`).
- `src/xmldsig.rs`: firma enveloped RSA-SHA1/SHA1 sobre un UBL con un
  `<ext:ExtensionContent>` vacio, igual que la clase de firma de la
  referencia PHP (`Id` de la firma: `GREENTER-SIGN`, igual que esa
  referencia). Tambien lee
  certificados `.pfx`/PKCS12 (`load_pfx`, en Rust puro via el crate
  `p12-keystore`, sin depender de OpenSSL nativo) -- SUNAT entrega el
  certificado digital en ese formato, no en PEM. Soporta tanto el esquema
  moderno (PBES2 + AES-256, el que usa OpenSSL 3 por defecto al exportar
  un .pfx) como los legacy (3DES/RC4) -- probado contra un .pfx sintetico
  de cada esquema (`tests/fixtures/cert_aes.pfx` y `cert.pfx`). Tambien
  verifica la firma de un documento ya firmado (`verify_signed_xml`), sin
  asumir que se firmo con el mismo metodo: lee del documento el algoritmo
  de firma/digest/canonicalizacion que declara (RSA-SHA1/256/512, C14N
  inclusivo o exclusivo con/sin comentarios).
- `src/ubl.rs`: generador UBL 2.1 para Factura/Boleta (Gravado/Exonerado/
  Inafecto/Gratuito, ICBPER, ISC, descuento global y por item,
  Detraccion, Percepcion).
- `src/note.rs`: generador UBL 2.1 para Nota de Credito/Debito, sobre la
  misma clasificacion tributaria de `ubl.rs` (incluye ICBPER e ISC).
- `src/despatch.rs`: generador UBL 2.1 para Guia de Remision Remitente
  (traslado publico o privado). Construccion/firma, mas el envio real via
  `src/gre_rest.rs` (API REST de GRE 2.0).
- `src/ubl.rs` / `src/note.rs` ademas cubren: forma de pago al credito con
  cuotas (`PaymentTerm::Credit`), tipo de operacion recibido del caller,
  nombre comercial/telefono/correo del emisor, direccion del cliente y
  codigo de producto por linea -- todo verificado byte a byte contra el
  XML real de la referencia PHP.
- `src/summary.rs` / `src/voided.rs`: generadores UBL para Resumen Diario
  de Boletas y Comunicacion de Baja.
- `src/soap.rs`: cliente SOAP 1.1 async `sendBill`, `sendSummary`,
  `sendPack` y `getStatus` (WS-Security UsernameToken, compresion .zip en
  `.ZIP`/`.XML` mayuscula -- confirmado contra el servicio real --, lectura
  del CDR insensible a mayusculas/minusculas, transporte `reqwest`).
  `send_bill_zip` acepta un .zip ya armado (p.ej. el que se guardo tras
  firmar) en vez de reconstruirlo siempre; `send_bill` lo arma y lo llama.
- `src/catalogs.rs`: catalogos SUNAT (Anexo N.° 8) usados por el resto de
  la libreria, con validacion `is_valid_*`.
- `src/gre_rest.rs`: cliente async de la API REST de GRE 2.0 (OAuth2 +
  JSON), replicando el cliente que la referencia PHP si tiene para esta
  (a diferencia de `sendPack`). Hosts configurables en tiempo de
  ejecucion (`GreRestConfig`, `None` = hosts reales de SUNAT por defecto,
  util para apuntar a un servidor falso en pruebas); `send_zip` acepta un
  .zip ya armado, igual que `soap::send_bill_zip`.

## Pruebas

```
cargo test
```

Para probar en vivo contra SUNAT BETA (red real, sin datos del usuario):

```
cargo run --example send_to_sunat_beta
cargo run --example send_note_to_sunat_beta
cargo run --example send_icbper_discount_to_sunat_beta
cargo run --example send_detraction_to_sunat_beta
cargo run --example send_isc_perception_to_sunat_beta
cargo run --example send_summary_to_sunat_beta
cargo run --example send_voided_to_sunat_beta
cargo run --example send_pack_to_sunat_beta
cargo run --example check_gre_rest_endpoint
```

Para construir y firmar (sin enviar, ver nota arriba) una Guia de Remision:

```
cargo run --example send_despatch_to_sunat_beta
```

Para probar en vivo el envoltorio SOAP de `getStatus` (con un ticket
invalido a proposito, ver nota arriba):

```
cargo run --example check_ticket_status
```
