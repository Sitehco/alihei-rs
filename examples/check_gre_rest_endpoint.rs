//! Prueba manual, en vivo, contra SUNAT real: confirma que el endpoint de
//! token OAuth2 de la API REST de GRE 2.0 responde y que la respuesta de
//! error se parsea correctamente.
//!
//! A diferencia de `MODDATOS`/`moddatos` (credenciales SOL publicas que
//! cualquiera puede usar para `sendBill` en BETA), esta API exige ademas
//! un `client_id`/`client_secret` propios, generados por el titular de un
//! RUC real desde el menu SOL ("Credenciales de API SUNAT") -- no existe
//! un client_id publico de pruebas equivalente a MODDATOS para este
//! flujo. Sin esas credenciales reales, esta prueba solo puede confirmar
//! que el endpoint existe y rechaza la solicitud con un error legible
//! (`cod`/`msg`), no un envio aceptado de punta a punta.
//!
//! `cargo run --example check_gre_rest_endpoint`

use alihei_rs::gre_rest::{self, Credentials};

#[tokio::main]
async fn main() {
    let credentials = Credentials {
        client_id: "00000000-0000-0000-0000-000000000000",
        client_secret: "invalido",
        username: "20000000001MODDATOS",
        password: "moddatos",
    };

    match gre_rest::get_token(&credentials, None).await {
        Ok(token) => println!("Token recibido (inesperado): {}", token.access_token),
        Err(e) => println!("SUNAT respondio (esperado, client_id invalido): {e}"),
    }
}
