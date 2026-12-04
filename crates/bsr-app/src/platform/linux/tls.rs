use std::sync::Arc;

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
