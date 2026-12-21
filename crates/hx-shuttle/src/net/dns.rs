//! Sends DNS queries to the server.

use std::io;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::mux::Mux;
use crate::proto::Target;

/// Programs have given up and asked again by then.
const TIMEOUT: Duration = Duration::from_secs(15);

/// The answer to `query`. An error means that the program gets none.
pub async fn resolve(mux: &Mux, query: &[u8]) -> io::Result<Vec<u8>> {
    let ask = async {
        let mut stream = mux.open(Target::DnsQuery).await?;
        let len = u16::try_from(query.len()).map_err(io::Error::other)?;
        stream.write_u16(len).await?;
        stream.write_all(query).await?;
        stream.flush().await?;
        let len = stream.read_u16().await?;
        let mut answer = vec![0; len.into()];
        stream.read_exact(&mut answer).await?;
        stream.shutdown().await?;
        if answer.is_empty() {
            return Err(io::Error::other("the server's resolver did not answer"));
        }
        Ok(answer)
    };
    tokio::time::timeout(TIMEOUT, ask).await?
}
