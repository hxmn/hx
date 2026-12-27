use std::io;
use std::net::SocketAddr;
use std::sync::Arc;

use quinn::{Connection, Endpoint, Incoming, VarInt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::join_target;
use crate::mux::Stream;
use crate::protocol::{ACCEPTED, Offer, Target};
use crate::quic::{self, Identity};

const PORT_RANGE: std::ops::RangeInclusive<u16> = 60001..=60010;

/// Offers the fast path for as long as `stream` lasts.
pub async fn offer_fast_path(mut stream: Stream, resolvers: &Arc<[SocketAddr]>) -> io::Result<()> {
    let wanted = Offer::read(&mut stream).await?;
    let Ok((endpoint, offer)) = open_endpoint(wanted) else {
        let none = Offer {
            port: 0,
            fingerprint: [0; 32],
        };
        return none.write(&mut stream).await;
    };
    offer.write(&mut stream).await?;
    tokio::select! {
        () = accept(&endpoint, resolvers) => {}
        _ = stream.read_u8() => {}
    }
    endpoint.close(VarInt::from_u32(0), b"");
    Ok(())
}

fn open_endpoint(wanted: Offer) -> Result<(Endpoint, Offer), String> {
    let socket = match wanted.port {
        0 => quic::bind_first_free(PORT_RANGE),
        port => quic::bind_first_free([port]),
    };
    let socket = socket.map_err(|err| err.to_string())?;
    let port = socket.local_addr().map_err(|err| err.to_string())?.port();
    let identity = Identity::new()?;
    let fingerprint = identity.fingerprint();
    let endpoint = quic::listen(socket, &identity, wanted.fingerprint)?;
    Ok((endpoint, Offer { port, fingerprint }))
}

async fn accept(endpoint: &Endpoint, resolvers: &Arc<[SocketAddr]>) {
    while let Some(incoming) = endpoint.accept().await {
        tokio::spawn(serve(incoming, Arc::clone(resolvers)));
    }
}

async fn serve(incoming: Incoming, resolvers: Arc<[SocketAddr]>) {
    let Ok(connection) = incoming.await else {
        return;
    };
    let streams = async {
        while let Ok(stream) = connection.accept_bi().await {
            let resolvers = Arc::clone(&resolvers);
            tokio::spawn(async move {
                let _ = on_stream(Stream::Quic(stream.into()), &resolvers).await;
            });
        }
    };
    tokio::join!(streams, echo_pings(&connection));
}

async fn on_stream(mut stream: Stream, resolvers: &[SocketAddr]) -> io::Result<()> {
    let target = Target::read(&mut stream).await?;
    stream.write_u8(ACCEPTED).await?;
    stream.flush().await?;
    join_target(stream, target, resolvers).await
}

async fn echo_pings(connection: &Connection) {
    while let Ok(ping) = connection.read_datagram().await {
        let _ = connection.send_datagram(ping);
    }
}
