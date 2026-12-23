//! alihei-rs: facturacion electronica SUNAT (Peru) en Rust.
//!
//! Firma XML-DSig "enveloped" compatible byte a byte con la que produce
//! la referencia PHP usada para validar esta libreria, generacion de UBL 2.1 (Factura/Boleta, Notas de
//! Credito/Debito, Guia de Remision) y cliente SOAP contra los webservices
//! de SUNAT.

pub mod c14n;
pub mod catalogs;
pub mod despatch;
pub mod gre_rest;
pub mod note;
pub mod soap;
pub mod summary;
pub mod ubl;
pub mod voided;
pub mod xmldsig;
