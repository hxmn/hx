//! One TCP connection of a program, ended here and carried on as a stream.

use std::io;
use std::sync::Arc;

use smoltcp::socket::tcp::State;
use tokio::sync::mpsc;

use super::packet::FlowKey;
use super::reply;
use super::socket::Flow;
use crate::activity::{Connection, State as Progress};
use crate::mux::{Mux, Stream};
use crate::proto::{Connect, FRAME_HEADER, MAX_FRAME, Target, read_frame, write_end};
use crate::relay::write_frame;
use crate::stats::Counters;

/// Chunks that may wait between the socket and the stream.
const CHUNKS: usize = 4;

/// A piece of a connection's data, or its regular end. A channel that closes
/// without `End` means that the connection broke.
enum Piece {
    Data(Vec<u8>),
    End,
}

/// Everything a connection needs besides its own packets.
#[derive(Clone)]
pub struct Context {
    pub mux: Mux,
    pub out: mpsc::Sender<Vec<u8>>,
    pub counters: Arc<Counters>,
    pub connection: Arc<Connection>,
}

/// Carries the connection that `syn` opens until it ends.
pub async fn run(
    key: FlowKey,
    target: Target,
    syn: Vec<u8>,
    seed: u64,
    mut packets: mpsc::Receiver<Vec<u8>>,
    context: Context,
) {
    let Ok(mut flow) = Flow::new(key, syn.clone(), seed) else {
        return;
    };
    let connecting = connect(&context.mux, target);
    tokio::pin!(connecting);
    let result = loop {
        tokio::select! {
            result = &mut connecting => break result,
            packet = packets.recv() => {
                let Some(packet) = packet else { return };
                flow.take(packet, &mut packets);
                flow.poll();
                // The program gave up: its RST has put the socket back.
                if flow.socket().state() != State::SynReceived {
                    return;
                }
            }
        }
    };
    let answer = match result {
        Ok((Connect::Connected, stream)) => {
            context.connection.set(Progress::Open);
            carry(flow, stream, packets, &context).await;
            return;
        }
        Ok((Connect::Refused, _)) => {
            context.connection.set(Progress::Refused);
            reply::tcp_reset(&syn)
        }
        Ok((Connect::Unreachable, _)) => {
            context.connection.set(Progress::Unreachable);
            reply::host_unreachable(&syn)
        }
        Err(_) => reply::tcp_reset(&syn),
    };
    if let Some(answer) = answer {
        let _ = context.out.send(answer).await;
    }
}

async fn connect(mux: &Mux, target: Target) -> io::Result<(Connect, Stream)> {
    use tokio::io::AsyncReadExt;
    let mut stream = mux.open(target).await?;
    let answer = Connect::from_byte(stream.read_u8().await?)?;
    Ok((answer, stream))
}

async fn carry(
    mut flow: Flow,
    stream: Stream,
    mut packets: mpsc::Receiver<Vec<u8>>,
    context: &Context,
) {
    let (reader, writer) = tokio::io::split(stream);
    let (up, up_queue) = mpsc::channel(CHUNKS);
    let (down_queue, mut down) = mpsc::channel(CHUNKS);
    tokio::spawn(write_stream(writer, up_queue));
    let reading = tokio::spawn(read_stream(reader, down_queue));
    let (counters, connection) = (&context.counters, &context.connection);

    // Data for the program that did not fit into the socket yet.
    let mut rest: Option<(Vec<u8>, usize)> = None;
    let mut up_ended = false;
    let mut down_ended = false;
    flow.socket().pause_synack(false);
    loop {
        flow.poll();

        // From the program to the stream.
        let mut up_full = false;
        let socket = flow.socket();
        while !up_ended && (socket.can_recv() || !socket.may_recv()) {
            // Before the handshake is over nothing can be received either.
            if socket.state() == State::SynReceived || socket.state() == State::Closed {
                break;
            }
            let Ok(permit) = up.try_reserve() else {
                if up.is_closed() {
                    socket.abort();
                }
                up_full = true;
                break;
            };
            if !socket.can_recv() {
                permit.send(Piece::End);
                up_ended = true;
                break;
            }
            let mut frame = vec![0; FRAME_HEADER + socket.recv_queue().min(MAX_FRAME)];
            let len = socket.recv_slice(&mut frame[FRAME_HEADER..]).unwrap_or(0);
            frame.truncate(FRAME_HEADER + len);
            Counters::add(&counters.up, len);
            Counters::add(&connection.up, len);
            permit.send(Piece::Data(frame));
        }

        // From the stream to the program.
        if let Some((data, sent)) = &mut rest {
            *sent += socket.send_slice(&data[*sent..]).unwrap_or(0);
            if *sent == data.len() {
                rest = None;
            }
        }
        if down_ended && rest.is_none() {
            socket.close();
        }

        // Send what the changes above allow: data, window updates, a FIN.
        flow.poll();
        flow.send_packets(&context.out).await;
        let state = flow.socket().state();
        if matches!(state, State::Closed | State::TimeWait | State::Listen) {
            break;
        }

        let delay = flow.delay();
        tokio::select! {
            packet = packets.recv() => {
                let Some(packet) = packet else { break };
                flow.take(packet, &mut packets);
            }
            _ = up.reserve(), if up_full => {}
            piece = down.recv(), if rest.is_none() && !down_ended => match piece {
                Some(Piece::Data(data)) => {
                    Counters::add(&counters.down, data.len());
                    Counters::add(&connection.down, data.len());
                    rest = Some((data, 0));
                }
                Some(Piece::End) => down_ended = true,
                None => {
                    flow.socket().abort();
                    flow.poll();
                    flow.send_packets(&context.out).await;
                    break;
                }
            },
            () = tokio::time::sleep(delay) => {}
        }
    }
    // If the program broke the connection, `End` was not sent, and closing
    // the channel without it makes the writer reset the stream.
    reading.abort();
}

async fn write_stream(mut stream: tokio::io::WriteHalf<Stream>, mut queue: mpsc::Receiver<Piece>) {
    while let Some(piece) = queue.recv().await {
        let result = match piece {
            Piece::Data(mut frame) => write_frame(&mut stream, &mut frame).await,
            Piece::End => write_end(&mut stream).await,
        };
        if result.is_err() {
            return;
        }
    }
}

async fn read_stream(mut stream: tokio::io::ReadHalf<Stream>, queue: mpsc::Sender<Piece>) {
    loop {
        let mut data = Vec::new();
        let piece = match read_frame(&mut stream, &mut data).await {
            Ok(Some(())) => Piece::Data(data),
            Ok(None) => Piece::End,
            Err(_) => return,
        };
        let ended = matches!(piece, Piece::End);
        if queue.send(piece).await.is_err() || ended {
            return;
        }
    }
}
