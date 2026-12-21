//! QUIC between hx and its server helper, for the fast path.
//!
//! Both sides make a certificate for the session and tell each other its
//! fingerprint over ssh. Nobody else is accepted, by either side.

use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{ClientConfig, Connection, Endpoint, EndpointConfig, ServerConfig, TransportConfig};
use quinn::{RecvStream, SendStream, VarInt};
use rcgen::{CertificateParams, KeyPair};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::aws_lc_rs::{self, kx_group::X25519MLKEM768};
use rustls::crypto::{CryptoProvider, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::version::TLS13;
use rustls::{CertificateError, DigitallySignedStruct, DistinguishedName, Error, SignatureScheme};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::mux::MAX_STREAMS;

/// Nobody checks the name; the fingerprint decides.
const NAME: &str = "hx-shuttle";

/// Both sides forget a connection after this much silence.
const IDLE: Duration = Duration::from_secs(20);

/// Room for bursts. The system may allow less.
const SOCKET_BUFFER: usize = 4 * 1024 * 1024;

pub type Fingerprint = [u8; 32];

/// The certificate of one side, for one session.
pub struct Identity {
    certificate: CertificateDer<'static>,
    key: PrivatePkcs8KeyDer<'static>,
}

impl Identity {
    pub fn new() -> Result<Self, String> {
        let make = || -> Result<Self, rcgen::Error> {
            let key = KeyPair::generate()?;
            let certificate = CertificateParams::new([NAME.to_string()])?.self_signed(&key)?;
            Ok(Self {
                certificate: certificate.der().clone(),
                key: key.serialize_der().into(),
            })
        };
        make().map_err(|err| format!("cannot make a certificate: {err}"))
    }

    pub fn fingerprint(&self) -> Fingerprint {
        fingerprint(&self.certificate)
    }
}

fn fingerprint(certificate: &CertificateDer<'_>) -> Fingerprint {
    *blake3::hash(certificate).as_bytes()
}

/// Accepts exactly one certificate.
#[derive(Debug)]
struct Pinned {
    expected: Fingerprint,
    provider: Arc<CryptoProvider>,
}

impl Pinned {
    fn check(&self, certificate: &CertificateDer<'_>) -> Result<(), Error> {
        if fingerprint(certificate) == self.expected {
            Ok(())
        } else {
            Err(CertificateError::ApplicationVerificationFailure.into())
        }
    }

    /// That the other side has the key to its certificate.
    fn signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let algorithms = &self.provider.signature_verification_algorithms;
        verify_tls13_signature(message, certificate, signature, algorithms)
    }

    fn schemes(&self) -> Vec<SignatureScheme> {
        let algorithms = &self.provider.signature_verification_algorithms;
        algorithms.supported_schemes()
    }
}

/// QUIC has no older version of TLS.
fn no_tls12() -> Result<HandshakeSignatureValid, Error> {
    Err(Error::General("TLS 1.2 is not used".into()))
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.check(certificate)
            .map(|()| ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        no_tls12()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.signature(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }
}

impl ClientCertVerifier for Pinned {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        self.check(certificate)
            .map(|()| ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        no_tls12()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.signature(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }
}

/// Only the key exchange that also holds against quantum computers, as in
/// recent versions of ssh: moving traffic from ssh to QUIC must not make it
/// weaker. Both sides are the same version of hx, so nothing older is needed.
fn provider() -> Arc<CryptoProvider> {
    Arc::new(CryptoProvider {
        kx_groups: vec![X25519MLKEM768],
        ..aws_lc_rs::default_provider()
    })
}

/// Accepts connections of the client with this fingerprint on `socket`.
/// Must be called inside a tokio runtime.
pub fn listen(
    socket: UdpSocket,
    identity: &Identity,
    client: Fingerprint,
) -> Result<Endpoint, String> {
    let provider = provider();
    let verifier = Pinned {
        expected: client,
        provider: Arc::clone(&provider),
    };
    let tls = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&TLS13])
        .map_err(|err| err.to_string())?
        .with_client_cert_verifier(Arc::new(verifier))
        .with_single_cert(
            vec![identity.certificate.clone()],
            identity.key.clone_key().into(),
        )
        .map_err(|err| err.to_string())?;
    let crypto = QuicServerConfig::try_from(tls).map_err(|err| err.to_string())?;
    let mut config = ServerConfig::with_crypto(Arc::new(crypto));
    config.transport_config(transport(MAX_STREAMS as u32));
    endpoint(socket, Some(config))
}

/// Connects through `socket` to the server with this fingerprint.
pub async fn connect(
    socket: UdpSocket,
    server: SocketAddrV4,
    identity: &Identity,
    expected: Fingerprint,
) -> Result<Connection, String> {
    let provider = provider();
    let verifier = Pinned {
        expected,
        provider: Arc::clone(&provider),
    };
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&TLS13])
        .map_err(|err| err.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_client_auth_cert(
            vec![identity.certificate.clone()],
            identity.key.clone_key().into(),
        )
        .map_err(|err| err.to_string())?;
    let crypto = QuicClientConfig::try_from(tls).map_err(|err| err.to_string())?;
    let mut config = ClientConfig::new(Arc::new(crypto));
    // The server never opens streams.
    config.transport_config(transport(0));
    let connecting = endpoint(socket, None)?
        .connect_with(config, server.into(), NAME)
        .map_err(|err| err.to_string())?;
    connecting.await.map_err(|err| err.to_string())
}

fn transport(streams: u32) -> Arc<TransportConfig> {
    let mut config = TransportConfig::default();
    config.max_concurrent_bidi_streams(streams.into());
    config.max_concurrent_uni_streams(VarInt::from_u32(0));
    config.max_idle_timeout(IDLE.try_into().ok());
    Arc::new(config)
}

fn endpoint(socket: UdpSocket, server: Option<ServerConfig>) -> Result<Endpoint, String> {
    let options = socket2::SockRef::from(&socket);
    let _ = options.set_recv_buffer_size(SOCKET_BUFFER);
    let _ = options.set_send_buffer_size(SOCKET_BUFFER);
    let runtime = Arc::new(quinn::TokioRuntime);
    Endpoint::new(EndpointConfig::default(), server, socket, runtime).map_err(|err| err.to_string())
}

/// A socket on every address of the server, on the first of `ports` that is
/// free.
pub fn bind(ports: impl IntoIterator<Item = u16>) -> io::Result<UdpSocket> {
    let mut last = io::Error::from(io::ErrorKind::AddrInUse);
    for port in ports {
        match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)) {
            Ok(socket) => return Ok(socket),
            Err(err) => last = err,
        }
    }
    Err(last)
}

/// Both halves of a stream.
pub struct QuicStream {
    send: SendStream,
    receive: RecvStream,
}

impl From<(SendStream, RecvStream)> for QuicStream {
    fn from((send, receive): (SendStream, RecvStream)) -> Self {
        Self { send, receive }
    }
}

impl AsyncRead for QuicStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        AsyncRead::poll_read(Pin::new(&mut self.receive), cx, buf)
    }
}

impl AsyncWrite for QuicStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        AsyncWrite::poll_write(Pin::new(&mut self.send), cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        AsyncWrite::poll_flush(Pin::new(&mut self.send), cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        AsyncWrite::poll_shutdown(Pin::new(&mut self.send), cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loopback() -> UdpSocket {
        UdpSocket::bind("127.0.0.1:0").unwrap()
    }

    fn address(socket: &UdpSocket) -> SocketAddrV4 {
        socket.local_addr().unwrap().to_string().parse().unwrap()
    }

    #[tokio::test]
    async fn only_the_two_that_know_each_other_connect() {
        let [server, client, stranger] = [(); 3].map(|()| Identity::new().unwrap());
        let socket = loopback();
        let to = address(&socket);
        let endpoint = listen(socket, &server, client.fingerprint()).unwrap();
        tokio::spawn(async move {
            while let Some(incoming) = endpoint.accept().await {
                tokio::spawn(async move {
                    if let Ok(connection) = incoming.await {
                        connection.closed().await;
                    }
                });
            }
        });

        let known = server.fingerprint();
        connect(loopback(), to, &client, known).await.unwrap();
        // A server that is not the one named over ssh.
        let wrong = stranger.fingerprint();
        assert!(connect(loopback(), to, &client, wrong).await.is_err());
        // The client learns only after the handshake that it is refused.
        let refused = match connect(loopback(), to, &stranger, known).await {
            Ok(connection) => {
                let closed = tokio::time::timeout(Duration::from_secs(5), connection.closed());
                closed.await.is_ok()
            }
            Err(_) => true,
        };
        assert!(refused);
    }

    #[test]
    fn the_next_free_port_is_taken() {
        let taken = bind([0]).unwrap();
        let port = taken.local_addr().unwrap().port();
        assert!(bind([port]).is_err());
        assert!(bind([port, 0]).is_ok());
    }
}
