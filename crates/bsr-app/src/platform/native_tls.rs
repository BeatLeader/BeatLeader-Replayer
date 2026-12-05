/// SChannel on Windows, Security.framework on Apple, with the system's certificate store.
pub(crate) fn tls_config() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build()
}

impl super::TlsStream for native_tls::TlsStream<std::net::TcpStream> {
    fn tcp(&self) -> &std::net::TcpStream {
        self.get_ref()
    }
}

/// The live socket's TLS over its connection, as the HTTP requests have it.
pub(crate) fn tls_stream(
    host: &str,
    tcp: std::net::TcpStream,
) -> std::io::Result<Box<dyn super::TlsStream>> {
    let connector = native_tls::TlsConnector::new().map_err(std::io::Error::other)?;
    let stream = connector
        .connect(host, tcp)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(Box::new(stream))
}
