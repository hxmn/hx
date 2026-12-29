use std::io;

use quinn::crypto::rustls::NoInitialCipherSuite;
use quinn::{ConnectError, ConnectionError};

/// Why there is no QUIC connection.
#[derive(Debug, thiserror::Error)]
pub enum QuicError {
    /// hx cannot identify itself.
    #[error("cannot make a certificate")]
    Certificate(#[from] rcgen::Error),
    /// TLS does not take the certificate or the settings.
    #[error(transparent)]
    Tls(#[from] rustls::Error),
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
