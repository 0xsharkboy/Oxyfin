//! A one-answer server on localhost, over TLS or not, and a fresh client for each request.
#![allow(clippy::unwrap_used, dead_code)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, Stream};

pub const CA: &[u8] = include_bytes!("../fixtures/tls/ca.der");
const SERVER: &[u8] = include_bytes!("../fixtures/tls/server.der");
const SERVER_KEY: &[u8] = include_bytes!("../fixtures/tls/server.key.der");
const ANSWER: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

fn answer(stream: &mut (impl Read + Write)) -> std::io::Result<()> {
    let mut request = [0; 4096];
    let _ = stream.read(&mut request)?;
    stream.write_all(ANSWER)?;
    stream.flush()
}

/// Serves every connection until the test ends, and returns the address.
pub fn serve(tls: bool) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    // The provider the client uses too.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let config = Arc::new(
        ServerConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(SERVER)],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(SERVER_KEY)),
            )
            .unwrap(),
    );
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            // A refused certificate ends the connection: the next one is served all the same.
            let _ = if tls {
                let mut connection = ServerConnection::new(Arc::clone(&config)).unwrap();
                answer(&mut Stream::new(&mut connection, &mut stream))
            } else {
                answer(&mut stream)
            };
        }
    });
    format!("{}://localhost:{port}/", if tls { "https" } else { "http" })
}

/// The status answered to a new client.
pub async fn get(url: &str) -> Result<u16, reqwest::Error> {
    let client = oxyfin_api::client_builder().no_proxy().build()?;
    Ok(client.get(url).send().await?.status().as_u16())
}
