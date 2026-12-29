//! QUIC between hx and its server helper, for the fast path (ADR-0010).

use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use quinn::crypto::rustls::{NoInitialCipherSuite, QuicClientConfig, QuicServerConfig};
use quinn::{ClientConfig, Connection, Endpoint, EndpointConfig, ServerConfig, TransportConfig};
use quinn::{ConnectError, ConnectionError, RecvStream, SendStream, VarInt};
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

const CERTIFICATE_NAME: &str = "hx-shuttle";

const IDLE_TIMEOUT: Duration = Duration::from_secs(20);

const SOCKET_BUFFER: usize = 4 * 1024 * 1024;

/// The BLAKE3 hash of a certificate.
pub type Fingerprint = [u8; 32];

/// Why there is no QUIC connection.
#[derive(Debug, thiserror::Error)]
pub enum QuicError {
    /// hx cannot identify itself.
    #[error("cannot make a certificate")]
    Certificate(#[from] rcgen::Error),
    /// TLS does not take the certificate or the settings.
    #[error(transparent)]
    Tls(#[from] Error),
    /// TLS has no cipher for the first packet.
    #[error(transparent)]
    NoCipher(#[from] NoInitialCipherSuite),
    /// The socket cannot be used.
    #[error(transparent)]
    Socket(#[from] io::Error),
    /// The connection cannot be started.
    #[error(transparent)]
    Start(#[from] ConnectError),
    /// The server did not accept the connection.
    #[error(transparent)]
    Refused(#[from] ConnectionError),
}

/// The certificate of one side, for one session.
pub struct Identity {
    certificate: CertificateDer<'static>,
    key: PrivatePkcs8KeyDer<'static>,
}

impl Identity {
    /// Makes a new key and a certificate for it.
    ///
    /// # Errors
    ///
    /// Fails when the system has no randomness for a key.
    pub fn new() -> Result<Self, QuicError> {
        let key = KeyPair::generate()?;
        let certificate =
            CertificateParams::new([CERTIFICATE_NAME.to_string()])?.self_signed(&key)?;
        Ok(Self {
            certificate: certificate.der().clone(),
            key: key.serialize_der().into(),
        })
    }

    /// What the other side has to expect.
    #[must_use]
    pub fn fingerprint(&self) -> Fingerprint {
        fingerprint(&self.certificate)
    }
}

fn fingerprint(certificate: &CertificateDer<'_>) -> Fingerprint {
    *blake3::hash(certificate).as_bytes()
}

#[derive(Debug)]
struct PinnedVerifier {
    expected: Fingerprint,
    provider: Arc<CryptoProvider>,
}

impl PinnedVerifier {
    fn check_certificate(&self, certificate: &CertificateDer<'_>) -> Result<(), Error> {
        if fingerprint(certificate) == self.expected {
            Ok(())
        } else {
            Err(CertificateError::ApplicationVerificationFailure.into())
        }
    }

    fn check_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let algorithms = &self.provider.signature_verification_algorithms;
        verify_tls13_signature(message, certificate, signature, algorithms)
    }

    fn supported_schemes(&self) -> Vec<SignatureScheme> {
        let algorithms = &self.provider.signature_verification_algorithms;
        algorithms.supported_schemes()
    }
}

fn refuse_tls12() -> Result<HandshakeSignatureValid, Error> {
    Err(Error::General("TLS 1.2 is not used".into()))
}

impl ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.check_certificate(certificate)
            .map(|()| ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        refuse_tls12()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.check_signature(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.supported_schemes()
    }
}

impl ClientCertVerifier for PinnedVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        self.check_certificate(certificate)
            .map(|()| ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        refuse_tls12()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.check_signature(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.supported_schemes()
    }
}

// As strong as the key exchange of ssh: docs/adrs/ADR-0010-shuttle-server-helper-and-transport.md
fn crypto_provider() -> Arc<CryptoProvider> {
    Arc::new(CryptoProvider {
        kx_groups: vec![X25519MLKEM768],
        ..aws_lc_rs::default_provider()
    })
}

/// Accepts connections of the client with this fingerprint on `socket`.
/// Must be called inside a tokio runtime.
///
/// # Errors
///
/// Fails when the certificate or the socket cannot be used.
pub fn listen(
    socket: UdpSocket,
    identity: &Identity,
    client: Fingerprint,
) -> Result<Endpoint, QuicError> {
    let provider = crypto_provider();
    let verifier = PinnedVerifier {
        expected: client,
        provider: Arc::clone(&provider),
    };
    let tls = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&TLS13])?
        .with_client_cert_verifier(Arc::new(verifier))
        .with_single_cert(
            vec![identity.certificate.clone()],
            identity.key.clone_key().into(),
        )?;
    let crypto = QuicServerConfig::try_from(tls)?;
    let mut config = ServerConfig::with_crypto(Arc::new(crypto));
    let streams = u32::try_from(MAX_STREAMS).unwrap_or(u32::MAX);
    config.transport_config(transport_config(streams));
    Ok(open_endpoint(socket, Some(config))?)
}

/// Connects through `socket` to the server with this fingerprint.
///
/// # Errors
///
/// Fails when nothing answers, or something with another certificate does.
pub async fn connect(
    socket: UdpSocket,
    server: SocketAddrV4,
    identity: &Identity,
    expected: Fingerprint,
) -> Result<Connection, QuicError> {
    let provider = crypto_provider();
    let verifier = PinnedVerifier {
        expected,
        provider: Arc::clone(&provider),
    };
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_client_auth_cert(
            vec![identity.certificate.clone()],
            identity.key.clone_key().into(),
        )?;
    let crypto = QuicClientConfig::try_from(tls)?;
    let mut config = ClientConfig::new(Arc::new(crypto));
    config.transport_config(transport_config(0));
    let connecting =
        open_endpoint(socket, None)?.connect_with(config, server.into(), CERTIFICATE_NAME)?;
    Ok(connecting.await?)
}

fn transport_config(streams: u32) -> Arc<TransportConfig> {
    let mut config = TransportConfig::default();
    config.max_concurrent_bidi_streams(streams.into());
    config.max_concurrent_uni_streams(VarInt::from_u32(0));
    config.max_idle_timeout(IDLE_TIMEOUT.try_into().ok());
    Arc::new(config)
}

fn open_endpoint(socket: UdpSocket, server: Option<ServerConfig>) -> io::Result<Endpoint> {
    let options = socket2::SockRef::from(&socket);
    let _ = options.set_recv_buffer_size(SOCKET_BUFFER);
    let _ = options.set_send_buffer_size(SOCKET_BUFFER);
    let runtime = Arc::new(quinn::TokioRuntime);
    Endpoint::new(EndpointConfig::default(), server, socket, runtime)
}

/// A socket on every address of the server, on the first of `ports` that is
/// free.
///
/// # Errors
///
/// Fails when none of `ports` is free.
pub fn bind_first_free(ports: impl IntoIterator<Item = u16>) -> io::Result<UdpSocket> {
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
        let wrong = stranger.fingerprint();
        assert!(connect(loopback(), to, &client, wrong).await.is_err());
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
        let taken = bind_first_free([0]).unwrap();
        let port = taken.local_addr().unwrap().port();
        assert!(bind_first_free([port]).is_err());
        assert!(bind_first_free([port, 0]).is_ok());
    }
}
