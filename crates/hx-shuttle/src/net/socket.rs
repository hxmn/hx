//! The TCP/IP stack of one connection (ADR-0009).

use std::collections::VecDeque;
use std::io;
use std::time::Duration;

use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{Checksum, Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::socket::tcp::{Socket, SocketBuffer};
use smoltcp::time::Instant;
use smoltcp::wire::{HardwareAddress, IpCidr};
use tokio::sync::mpsc;

use super::MTU;
use super::packet::FlowKey;

const BUFFER_SIZE: usize = 256 * 1024;

const MAX_BURST: usize = 64;

#[derive(Default)]
struct PacketQueue {
    from_program: VecDeque<Vec<u8>>,
    to_program: Vec<Vec<u8>>,
}

struct Received(Vec<u8>);

impl RxToken for Received {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.0)
    }
}

struct Sending<'a>(&'a mut Vec<Vec<u8>>);

impl TxToken for Sending<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        let mut packet = vec![0; len];
        let result = f(&mut packet);
        self.0.push(packet);
        result
    }
}

impl Device for PacketQueue {
    type RxToken<'a> = Received;
    type TxToken<'a> = Sending<'a>;

    fn receive(&mut self, _: Instant) -> Option<(Received, Sending<'_>)> {
        let packet = self.from_program.pop_front()?;
        Some((Received(packet), Sending(&mut self.to_program)))
    }

    fn transmit(&mut self, _: Instant) -> Option<Sending<'_>> {
        Some(Sending(&mut self.to_program))
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut capabilities = DeviceCapabilities::default();
        capabilities.medium = Medium::Ip;
        capabilities.max_transmission_unit = MTU.into();
        capabilities.checksum.ipv4 = Checksum::Tx;
        capabilities.checksum.tcp = Checksum::Tx;
        capabilities
    }
}

/// The stack of one connection.
pub struct Flow {
    queue: PacketQueue,
    interface: Interface,
    sockets: SocketSet<'static>,
    handle: SocketHandle,
}

impl Flow {
    /// Starts with `syn` received and no answer sent yet.
    ///
    /// # Errors
    ///
    /// Fails when `syn` does not open a connection to the target of `key`.
    pub fn new(key: FlowKey, syn: Vec<u8>, seed: u64) -> io::Result<Flow> {
        let mut queue = PacketQueue::default();
        let mut config = Config::new(HardwareAddress::Ip);
        config.random_seed = seed;
        let mut interface = Interface::new(config, &mut queue, Instant::now());
        let own = *key.target.ip();
        interface.update_ip_addrs(|addresses| {
            let _ = addresses.push(IpCidr::new(own.into(), 32));
        });
        interface
            .routes_mut()
            .add_default_ipv4_route(own)
            .map_err(io::Error::other)?;
        let buffer = || SocketBuffer::new(vec![0; BUFFER_SIZE]);
        let mut socket = Socket::new(buffer(), buffer());
        socket.set_nagle_enabled(false);
        socket.set_ack_delay(None);
        socket.pause_synack(true);
        socket.listen(key.target).map_err(io::Error::other)?;
        let mut sockets = SocketSet::new(Vec::new());
        let handle = sockets.add(socket);
        queue.from_program.push_back(syn);
        let mut flow = Flow {
            queue,
            interface,
            sockets,
            handle,
        };
        flow.poll();
        Ok(flow)
    }

    /// Lets the TCP stack do what is due.
    pub fn poll(&mut self) {
        self.interface
            .poll(Instant::now(), &mut self.queue, &mut self.sockets);
    }

    /// The socket of the connection.
    pub fn socket(&mut self) -> &mut Socket<'static> {
        self.sockets.get_mut(self.handle)
    }

    /// When the stack wants to be polled again without any other event.
    pub fn poll_delay(&mut self) -> Duration {
        self.interface
            .poll_delay(Instant::now(), &self.sockets)
            .map_or(Duration::from_secs(3600), Into::into)
    }

    /// Hands the waiting packets to the TUN device.
    pub async fn send_packets(&mut self, to_tun: &mpsc::Sender<Vec<u8>>) {
        for packet in self.queue.to_program.drain(..) {
            let _ = to_tun.send(packet).await;
        }
    }

    /// Takes packets that are already waiting, up to a limit.
    pub fn take_packets(&mut self, first: Vec<u8>, packets: &mut mpsc::Receiver<Vec<u8>>) {
        self.queue.from_program.push_back(first);
        while self.queue.from_program.len() < MAX_BURST {
            match packets.try_recv() {
                Ok(packet) => self.queue.from_program.push_back(packet),
                Err(_) => break,
            }
        }
    }
}
