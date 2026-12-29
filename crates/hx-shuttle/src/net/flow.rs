//! One TCP connection of a program, ended here and carried on as a stream.

use std::io;
use std::sync::Arc;

use smoltcp::socket::tcp::State;
use tokio::sync::mpsc;

use super::packet::FlowKey;
use super::reply;
use super::socket::Flow;
use crate::activity::{Connection, ConnectionState};
use crate::mux::{Mux, Stream};
use crate::protocol::{ConnectResult, FRAME_HEADER, MAX_FRAME, Target, read_frame, write_end};
use crate::relay::write_frame;
use crate::statistics::Counters;

const PIECE_QUEUE: usize = 4;

enum Piece {
    Frame(Vec<u8>),
    End,
}

/// Everything a connection needs besides its own packets.
#[derive(Clone)]
pub struct FlowContext {
    /// Where to open the stream.
    pub mux: Mux,
    /// Takes the packets for the program.
    pub to_tun: mpsc::Sender<Vec<u8>>,
    /// The totals of the session.
    pub counters: Arc<Counters>,
    /// Where this connection is shown.
    pub connection: Arc<Connection>,
}

/// Carries the connection that `syn` opens until it ends.
pub async fn run_flow(
    key: FlowKey,
    target: Target,
    syn: Vec<u8>,
    seed: u64,
    mut packets: mpsc::Receiver<Vec<u8>>,
    context: FlowContext,
) {
    let Ok(mut flow) = Flow::new(key, syn.clone(), seed) else {
        return;
    };
    let connecting = open_stream(&context.mux, target);
    tokio::pin!(connecting);
    let result = loop {
        tokio::select! {
            result = &mut connecting => break result,
            packet = packets.recv() => {
                let Some(packet) = packet else { return };
                flow.take_packets(packet, &mut packets);
                flow.poll();
                if flow.socket().state() != State::SynReceived {
                    return;
                }
            }
        }
    };
    let answer = match result {
        Ok((ConnectResult::Connected, stream)) => {
            context.connection.set_state(ConnectionState::Open);
            carry(flow, stream, packets, &context).await;
            return;
        }
        Ok((ConnectResult::Refused, _)) => {
            context.connection.set_state(ConnectionState::Refused);
            reply::tcp_reset(&syn)
        }
        Ok((ConnectResult::Unreachable, _)) => {
            context.connection.set_state(ConnectionState::Unreachable);
            reply::host_unreachable(&syn)
        }
        Err(_) => reply::tcp_reset(&syn),
    };
    if let Some(answer) = answer {
        let _ = context.to_tun.send(answer).await;
    }
}

async fn open_stream(mux: &Mux, target: Target) -> io::Result<(ConnectResult, Stream)> {
    use tokio::io::AsyncReadExt;
    let mut stream = mux.open(target).await?;
    let answer = ConnectResult::from_byte(stream.read_u8().await?)?;
    Ok((answer, stream))
}

async fn carry(
    mut flow: Flow,
    stream: Stream,
    mut packets: mpsc::Receiver<Vec<u8>>,
    context: &FlowContext,
) {
    let (reader, writer) = tokio::io::split(stream);
    let (up, up_queue) = mpsc::channel(PIECE_QUEUE);
    let (down_queue, mut down) = mpsc::channel(PIECE_QUEUE);
    tokio::spawn(write_stream(writer, up_queue));
    let reading = tokio::spawn(read_stream(reader, down_queue));
    let (counters, connection) = (&context.counters, &context.connection);

    let mut rest: Option<(Vec<u8>, usize)> = None;
    let mut up_ended = false;
    let mut down_ended = false;
    flow.socket().pause_synack(false);
    loop {
        flow.poll();

        let mut up_full = false;
        let socket = flow.socket();
        while !up_ended && (socket.can_recv() || !socket.may_recv()) {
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
            permit.send(Piece::Frame(frame));
        }

        if let Some((data, sent)) = &mut rest {
            *sent += socket
                .send_slice(data.get(*sent..).unwrap_or_default())
                .unwrap_or(0);
            if *sent == data.len() {
                rest = None;
            }
        }
        if down_ended && rest.is_none() {
            socket.close();
        }

        flow.poll();
        flow.send_packets(&context.to_tun).await;
        let state = flow.socket().state();
        if matches!(state, State::Closed | State::TimeWait | State::Listen) {
            break;
        }

        let delay = flow.poll_delay();
        tokio::select! {
            packet = packets.recv() => {
                let Some(packet) = packet else { break };
                flow.take_packets(packet, &mut packets);
            }
            _ = up.reserve(), if up_full => {}
            piece = down.recv(), if rest.is_none() && !down_ended => match piece {
                Some(Piece::Frame(data)) => {
                    Counters::add(&counters.down, data.len());
                    Counters::add(&connection.down, data.len());
                    rest = Some((data, 0));
                }
                Some(Piece::End) => down_ended = true,
                None => {
                    flow.socket().abort();
                    flow.poll();
                    flow.send_packets(&context.to_tun).await;
                    break;
                }
            },
            () = tokio::time::sleep(delay) => {}
        }
    }
    // Without an end frame the other side sees a broken connection: docs/specs/SPEC-0006-shuttle-protocol.md
    reading.abort();
}

async fn write_stream(mut stream: tokio::io::WriteHalf<Stream>, mut queue: mpsc::Receiver<Piece>) {
    while let Some(piece) = queue.recv().await {
        let result = match piece {
            Piece::Frame(mut frame) => write_frame(&mut stream, &mut frame).await,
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
            Ok(Some(())) => Piece::Frame(data),
            Ok(None) => Piece::End,
            Err(_) => return,
        };
        let ended = matches!(piece, Piece::End);
        if queue.send(piece).await.is_err() || ended {
            return;
        }
    }
}
