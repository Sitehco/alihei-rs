//! Prueba manual, en vivo, contra el ambiente BETA real de SUNAT:
//! consulta un ticket (invalido a proposito, ya que esta libreria
//! todavia no implementa `sendPack`/`sendSummary`, los unicos que
//! generan un ticket real) solo para confirmar que el envoltorio SOAP
//! de `getStatus` (URL, SOAPAction, credenciales, parseo de la
//! respuesta/fault) funciona contra el servicio real, no solo contra
//! XML sintetico en los tests unitarios.
//!
//! `cargo run --example check_ticket_status`

use alihei_rs::soap::{self, TicketStatus};

#[tokio::main]
async fn main() {
    let ruc = "20000000001";
    match soap::get_status(soap::BETA_ENDPOINT, &format!("{ruc}MODDATOS"), "moddatos", "0000000000").await {
        Ok(TicketStatus::Pending) => println!("ticket pendiente"),
        Ok(TicketStatus::Processed { status_code, result }) => {
            println!("procesado [{status_code}], CDR: {}", result.cdr_file_name)
        }
        Ok(TicketStatus::Unknown(code)) => println!("codigo de estado desconocido: {code}"),
        Err(e) => println!("SUNAT respondio (esperado, el ticket es invalido): {e}"),
    }
}
