//! Programs, hx and the server helper joined in one process: packets in
//! memory on one side, real sockets on loopback on the other.

use anyhow::{Context, Result};
use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;

use hx_shuttle::activity::{ConnectionState, DnsAnswer};
use hx_shuttle::mux::{self, Mux, Stream};
use hx_shuttle::net::MTU;
use hx_shuttle::net::reply;
use hx_shuttle::net::stack::Stack;
use hx_shuttle::protocol::{Offer, Target};
use hx_shuttle::quic::{self, Identity};
use hx_shuttle::server;
use hx_shuttle::statistics::Counters;
use hx_shuttle::transport::Transport;
use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::socket::tcp::{Socket, SocketBuffer, State};
use smoltcp::time::Instant;
use smoltcp::wire::{HardwareAddress, IpCidr, IpProtocol, Ipv4Packet, UdpPacket};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::{mpsc, watch};

const PROGRAM: Ipv4Addr = Ipv4Addr::new(198, 18, 0, 1);
const LIMIT: Duration = Duration::from_secs(20);

#[derive(Default)]
struct Wire {
    to_program: VecDeque<Vec<u8>>,
    from_program: Vec<Vec<u8>>,
}

struct Received(Vec<u8>);
struct Sending<'a>(&'a mut Vec<Vec<u8>>);

impl RxToken for Received {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.0)
    }
}

impl TxToken for Sending<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        let mut packet = vec![0; len];
        let result = f(&mut packet);
        self.0.push(packet);
        result
    }
}

impl Device for Wire {
    type RxToken<'a> = Received;
    type TxToken<'a> = Sending<'a>;

    fn receive(&mut self, _: Instant) -> Option<(Received, Sending<'_>)> {
        let packet = self.to_program.pop_front()?;
        Some((Received(packet), Sending(&mut self.from_program)))
    }

    fn transmit(&mut self, _: Instant) -> Option<Sending<'_>> {
        Some(Sending(&mut self.from_program))
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut capabilities = DeviceCapabilities::default();
        capabilities.medium = Medium::Ip;
        capabilities.max_transmission_unit = MTU.into();
        capabilities
    }
}

struct Machine {
    stack: Stack,
    packets: mpsc::Receiver<Vec<u8>>,
    link: watch::Sender<Option<Mux>>,
    counters: Arc<Counters>,
    wire: Wire,
    interface: Interface,
    sockets: SocketSet<'static>,
    _arrangement: Option<(Mux, Stream)>,
}

const BOTH: [Transport; 2] = [Transport::Ssh, Transport::Quic];

impl Machine {
    fn new(resolver: std::net::SocketAddr) -> Result<Self> {
        let (hx, helper) = tokio::io::duplex(256 * 1024);
        tokio::spawn(server::serve(helper, vec![resolver]));
        Self::with_link(hx)
    }

    fn with_link(hx: DuplexStream) -> Result<Self> {
        let (link, receiver) = watch::channel(Some(mux::client(hx)));
        let (sender, packets) = mpsc::channel(1024);
        let counters = Arc::new(Counters::default());
        let ssh = "203.0.113.1:22".parse()?;
        let stack = Stack::new(ssh, receiver, sender, Arc::clone(&counters));
        let mut wire = Wire::default();
        let config = Config::new(HardwareAddress::Ip);
        let mut interface = Interface::new(config, &mut wire, Instant::now());
        let mut added = Ok(());
        interface.update_ip_addrs(|list| added = list.push(IpCidr::new(PROGRAM.into(), 30)));
        added.ok().context("no room for the address")?;
        interface.routes_mut().add_default_ipv4_route(PROGRAM)?;
        Ok(Self {
            stack,
            packets,
            link,
            counters,
            wire,
            interface,
            sockets: SocketSet::new(vec![]),
            _arrangement: None,
        })
    }

    async fn over(via: Transport, resolver: std::net::SocketAddr) -> Result<Self> {
        let mut machine = Self::new(resolver)?;
        if via == Transport::Quic {
            let ssh = machine.link.borrow().clone().context("no link")?;
            let identity = Identity::new().map_err(anyhow::Error::msg)?;
            let mut stream = ssh.open(Target::FastPath).await?;
            let fingerprint = identity.fingerprint();
            let offer = Offer {
                port: 0,
                fingerprint,
            };
            offer.write(&mut stream).await?;
            let offer = Offer::read(&mut stream).await?;
            let socket = std::net::UdpSocket::bind("127.0.0.1:0")?;
            let server = SocketAddrV4::new(Ipv4Addr::LOCALHOST, offer.port);
            let connection = quic::connect(socket, server, &identity, offer.fingerprint);
            let mux = Mux::Quic(connection.await.map_err(anyhow::Error::msg)?);
            machine.link.send_replace(Some(mux));
            machine._arrangement = Some((ssh, stream));
        }
        Ok(machine)
    }

    fn connect(&mut self, target: SocketAddrV4, port: u16) -> Result<SocketHandle> {
        let buffer = || SocketBuffer::new(vec![0; 64 * 1024]);
        let mut socket = Socket::new(buffer(), buffer());
        socket.connect(self.interface.context(), target, port)?;
        Ok(self.sockets.add(socket))
    }

    fn socket(&mut self, handle: SocketHandle) -> &mut Socket<'static> {
        self.sockets.get_mut(handle)
    }

    async fn until(&mut self, mut done: impl FnMut(&mut Self) -> bool) {
        let work = async {
            loop {
                self.interface
                    .poll(Instant::now(), &mut self.wire, &mut self.sockets);
                for packet in std::mem::take(&mut self.wire.from_program) {
                    self.stack.on_packet(&packet);
                }
                if done(self) {
                    return;
                }
                let next = tokio::time::timeout(Duration::from_millis(5), self.packets.recv());
                if let Ok(Some(packet)) = next.await {
                    self.wire.to_program.push_back(packet);
                    while let Ok(packet) = self.packets.try_recv() {
                        self.wire.to_program.push_back(packet);
                    }
                }
            }
        };
        tokio::time::timeout(LIMIT, work)
            .await
            .expect("nothing happened");
    }

    async fn state(&mut self, handle: SocketHandle, wanted: State) {
        self.until(|machine| machine.socket(handle).state() == wanted)
            .await;
    }

    async fn exchange(&mut self, handle: SocketHandle, bytes: &[u8]) -> Result<Vec<u8>> {
        let (mut sent, mut received) = (0, Vec::new());
        self.until(|machine| {
            let socket = machine.socket(handle);
            if sent < bytes.len() && socket.can_send() {
                sent += socket.send_slice(&bytes[sent..]).unwrap_or(0);
                if sent == bytes.len() {
                    socket.close();
                }
            }
            while socket.can_recv() {
                let Ok(more) = socket.recv(|chunk| (chunk.len(), chunk.to_vec())) else {
                    break;
                };
                received.extend_from_slice(&more);
            }
            sent == bytes.len() && !socket.may_recv() && socket.state() != State::SynSent
        })
        .await;
        Ok(received)
    }
}

fn closed_address() -> Result<std::net::SocketAddr> {
    Ok("127.0.0.1:9".parse()?)
}

async fn listener() -> Result<(TcpListener, SocketAddrV4)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    Ok((listener, SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)))
}

async fn echo(listener: TcpListener) {
    while let Ok((mut socket, _)) = listener.accept().await {
        tokio::spawn(async move {
            let mut bytes = Vec::new();
            socket.read_to_end(&mut bytes).await?;
            socket.write_all(&bytes).await
        });
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn data_and_half_closed_connections_get_through() {
    for via in BOTH {
        let (listener, target) = listener().await.unwrap();
        tokio::spawn(echo(listener));
        let mut machine = Machine::over(via, closed_address().unwrap()).await.unwrap();
        let bytes: Vec<u8> = (0..3_000_000_u32).map(|n| (n % 251) as u8).collect();
        let handle = machine.connect(target, 40000).unwrap();
        let answer = machine.exchange(handle, &bytes).await.unwrap();
        assert!(answer == bytes, "{} of {} bytes", answer.len(), bytes.len());
        let count = |counter: &std::sync::atomic::AtomicU64| {
            counter.load(std::sync::atomic::Ordering::Relaxed) as usize
        };
        assert_eq!(count(&machine.counters.up), bytes.len());
        assert_eq!(count(&machine.counters.down), bytes.len());
        let shown = machine.counters.activity.snapshot().connections;
        assert_eq!(shown.len(), 1);
        assert_eq!((shown[0].target, shown[0].port), (target, 40000));
        assert_eq!(shown[0].via, via);
        assert_eq!((shown[0].up, shown[0].down), (3_000_000, 3_000_000));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn many_connections_get_through_at_once() {
    for via in BOTH {
        let (listener, target) = listener().await.unwrap();
        let mut machine = Machine::over(via, closed_address().unwrap()).await.unwrap();
        let handles: Vec<_> = (0..100)
            .map(|n| machine.connect(target, 40000 + n).unwrap())
            .collect();
        machine
            .until(|m| {
                handles
                    .iter()
                    .all(|h| m.socket(*h).state() == State::Established)
            })
            .await;
        drop(listener);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_syn_is_held_and_a_refusal_is_passed_on() {
    for via in BOTH {
        let (listener, target) = listener().await.unwrap();
        drop(listener);
        let mut machine = Machine::over(via, closed_address().unwrap()).await.unwrap();
        let handle = machine.connect(target, 40000).unwrap();
        let mut established = false;
        machine
            .until(|machine| {
                let state = machine.socket(handle).state();
                established |= state == State::Established;
                state == State::Closed
            })
            .await;
        assert!(!established, "the program saw a connection that never was");
        let shown = machine.counters.activity.snapshot().connections;
        assert_eq!(shown[0].state, ConnectionState::Refused);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reset_by_the_server_is_a_reset_for_the_program() {
    for via in BOTH {
        let (listener, target) = listener().await.unwrap();
        let mut machine = Machine::over(via, closed_address().unwrap()).await.unwrap();
        let handle = machine.connect(target, 40000).unwrap();
        machine.state(handle, State::Established).await;
        let (socket, _) = listener.accept().await.unwrap();
        socket.set_zero_linger().unwrap();
        drop(socket);
        machine.state(handle, State::Closed).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reset_by_the_program_reaches_the_server() {
    for via in BOTH {
        let (listener, target) = listener().await.unwrap();
        let mut machine = Machine::over(via, closed_address().unwrap()).await.unwrap();
        let handle = machine.connect(target, 40000).unwrap();
        machine.state(handle, State::Established).await;
        let (mut socket, _) = listener.accept().await.unwrap();
        machine.socket(handle).abort();
        let mut reading = tokio::spawn(async move { socket.read_u8().await });
        machine.until(|_| reading.is_finished()).await;
        let err = (&mut reading).await.unwrap().unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::ConnectionReset);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_tunnel_resets_connections_and_refuses_new_ones() {
    let (listener, target) = listener().await.unwrap();
    let (hx, helper) = tokio::io::duplex(1024);
    let helper = tokio::spawn(server::serve(helper, vec![]));
    let mut machine = Machine::with_link(hx).unwrap();
    let open = machine.connect(target, 40000).unwrap();
    machine.state(open, State::Established).await;
    helper.abort();
    machine.link.send_replace(None);
    machine.state(open, State::Closed).await;
    let new = machine.connect(target, 40001).unwrap();
    machine.state(new, State::Closed).await;
    drop(listener);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_tunnel_refuses_to_carry_itself() {
    let mut machine = Machine::new(closed_address().unwrap()).unwrap();
    let handle = machine
        .connect("203.0.113.1:22".parse().unwrap(), 40000)
        .unwrap();
    machine.state(handle, State::Closed).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn dns_to_any_address_is_answered_by_the_servers_resolver() {
    for via in BOTH {
        let resolver = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let address = resolver.local_addr().unwrap();
        tokio::spawn(async move {
            let mut query = [0; 512];
            loop {
                let (len, from) = resolver.recv_from(&mut query).await.unwrap();
                resolver.send_to(b"??wrong", from).await.unwrap();
                let answer = [&query[..len], b" answered"].concat();
                resolver.send_to(&answer, from).await.unwrap();
            }
        });
        let mut machine = Machine::over(via, address).await.unwrap();
        let program = SocketAddrV4::new(PROGRAM, 5353);
        for asked in ["198.18.0.2:53", "8.8.8.8:53"] {
            let asked = asked.parse().unwrap();
            machine
                .stack
                .on_packet(&reply::udp_packet(program, asked, b"id query"));
            let packet = tokio::time::timeout(LIMIT, machine.packets.recv())
                .await
                .unwrap()
                .unwrap();
            let ip = Ipv4Packet::new_checked(&packet[..]).unwrap();
            assert_eq!((ip.src_addr(), ip.dst_addr()), (*asked.ip(), PROGRAM));
            assert_eq!(ip.next_header(), IpProtocol::Udp);
            let udp = UdpPacket::new_checked(ip.payload()).unwrap();
            assert_eq!((udp.src_port(), udp.dst_port()), (53, 5353));
            assert_eq!(udp.payload(), b"id query answered");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_is_known_when_the_program_gets_its_address() {
    let (listener, target) = listener().await.unwrap();
    let resolver = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let address = resolver.local_addr().unwrap();
    tokio::spawn(async move {
        let mut query = [0; 512];
        let (len, from) = resolver.recv_from(&mut query).await.unwrap();
        let mut answer = query[..len].to_vec();
        answer[2] |= 0x80;
        answer[7] = 1;
        answer.extend(b"\xc0\x0c\0\x01\0\x01\0\0\0\x3c\0\x04\x7f\0\0\x01");
        resolver.send_to(&answer, from).await.unwrap();
    });
    let mut machine = Machine::new(address).unwrap();
    let query = b"\0\x07\x01\0\0\x01\0\0\0\0\0\0\x04test\0\0\x01\0\x01";
    let asked = "8.8.8.8:53".parse().unwrap();
    let program = SocketAddrV4::new(PROGRAM, 5353);
    machine
        .stack
        .on_packet(&reply::udp_packet(program, asked, query));
    tokio::time::timeout(LIMIT, machine.packets.recv())
        .await
        .unwrap()
        .unwrap();
    let handle = machine.connect(target, 40000).unwrap();
    machine.state(handle, State::Established).await;

    let shown = machine.counters.activity.snapshot();
    assert_eq!(shown.connections[0].name.as_deref(), Some("test"));
    assert_eq!(shown.connections[0].state, ConnectionState::Open);
    let lookup = &shown.lookups[0];
    assert_eq!((&*lookup.name, &*lookup.record_type), ("test", "A"));
    let loopback = Ipv4Addr::LOCALHOST.into();
    assert_eq!(lookup.answer, DnsAnswer::Addresses(vec![loopback]));
    drop(listener);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_server_acknowledges_streams_at_once() {
    let (hx, helper) = tokio::io::duplex(1024 * 1024);
    tokio::spawn(server::serve(helper, vec![]));
    let mux = mux::client(hx);
    let mut streams = Vec::new();
    for _ in 0..600 {
        let open = mux.open(Target::DnsQuery);
        streams.push(tokio::time::timeout(LIMIT, open).await.unwrap().unwrap());
    }
    let mut control = mux.open(Target::Control).await.unwrap();
    control.write_u32(7).await.unwrap();
    control.flush().await.unwrap();
    assert_eq!(control.read_u32().await.unwrap(), 7);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_fast_path_ends_with_the_connection_that_arranged_it() {
    let (listener, target) = listener().await.unwrap();
    let mut machine = Machine::over(Transport::Quic, closed_address().unwrap())
        .await
        .unwrap();
    let open = machine.connect(target, 40000).unwrap();
    machine.state(open, State::Established).await;
    machine._arrangement = None;
    machine.state(open, State::Closed).await;
    drop(listener);
}
