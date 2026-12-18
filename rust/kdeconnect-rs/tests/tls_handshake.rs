//! Both TLS roles against each other, with fresh certificates.

use kdeconnect_rs::{config::Config, tls};
use rustls::pki_types::ServerName;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn client_and_server_complete_a_handshake() {
    let dir = std::env::temp_dir().join(format!("kdeconnect-rs-tls-{}", std::process::id()));
    let a = Config::load_or_create(&dir.join("a"), Some("A")).unwrap();
    let b = Config::load_or_create(&dir.join("b"), Some("B")).unwrap();
    let (ca, cb) = tokio::io::duplex(64 * 1024);
    let client =
        tokio_rustls::TlsConnector::from(tls::client_config(&a.cert_der, &a.key_pem).unwrap());
    let server = tokio_rustls::TlsAcceptor::from(
        tls::server_config(&b.cert_der, &b.key_pem, false).unwrap(),
    );
    let name = ServerName::IpAddress(std::net::Ipv4Addr::LOCALHOST.into());
    let (c, s) = tokio::join!(client.connect(name, ca), server.accept(cb));
    let (mut c, mut s) = (c.expect("client"), s.expect("server"));
    assert_eq!(
        c.get_ref().1.peer_certificates().unwrap()[0].as_ref(),
        b.cert_der.as_slice()
    );
    assert_eq!(
        s.get_ref().1.peer_certificates().unwrap()[0].as_ref(),
        a.cert_der.as_slice()
    );
    c.write_all(b"hi\n").await.unwrap();
    c.flush().await.unwrap();
    let mut buf = [0u8; 3];
    s.read_exact(&mut buf).await.unwrap();
    assert_eq!(&buf, b"hi\n");
    let _ = std::fs::remove_dir_all(dir);
}
