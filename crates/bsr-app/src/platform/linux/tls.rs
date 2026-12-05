use std::sync::{Arc, OnceLock};

/// rustls with ring (the AppImage runs on distributions with other OpenSSL versions) and the system's certificates.
pub(crate) fn tls_config() -> ureq::tls::TlsConfig {
    let found = rustls_native_certs::load_native_certs();
    for e in &found.errors {
        eprintln!("TLS: the system's certificates: {e}");
    }
    let certificates: Vec<ureq::tls::Certificate<'static>> = found
        .certs
        .iter()
        .map(|c| ureq::tls::Certificate::from_der(c.as_ref()).to_owned())
        .collect();
    println!(
        "{}",
        serde_json::json!({"event": "tlsRoots", "certificates": certificates.len(), "errors": found.errors.len(), "provider": "rustls+ring"})
    );
    ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .root_certs(ureq::tls::RootCerts::new_with_certs(&certificates))
        .build()
}

/// The live socket's client configuration: the same provider and certificates.
fn socket_config() -> std::io::Result<Arc<rustls::ClientConfig>> {
    static CONFIG: OnceLock<Result<Arc<rustls::ClientConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            for certificate in rustls_native_certs::load_native_certs().certs {
                let _ = roots.add(certificate);
            }
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map(|b| Arc::new(b.with_root_certificates(roots).with_no_client_auth()))
                .map_err(|e| e.to_string())
        })
        .clone()
        .map_err(std::io::Error::other)
}

impl super::super::TlsStream
    for rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>
{
    fn tcp(&self) -> &std::net::TcpStream {
        &self.sock
    }
}

pub(crate) fn tls_stream(
    host: &str,
    tcp: std::net::TcpStream,
) -> std::io::Result<Box<dyn super::super::TlsStream>> {
    let name =
        rustls::pki_types::ServerName::try_from(host.to_owned()).map_err(std::io::Error::other)?;
    let connection =
        rustls::ClientConnection::new(socket_config()?, name).map_err(std::io::Error::other)?;
    Ok(Box::new(rustls::StreamOwned::new(connection, tcp)))
}
