//! The packet engine. Every packet from an app in the VPN arrives here.
//!
//! For each new connection it asks the [`Host`] (Java on Android) which app made
//! it and what to do:
//!  - Refuse:  the app's internet is cut. Answer with an instant refusal.
//!  - Forward: only ads are blocked for this app. DNS questions for ad servers
//!             get "no such domain" (and are counted); everything else is passed
//!             on to the real internet through ipstack, a small TCP/IP stack.
//!
//! It runs on one thread and sleeps until a packet or a reply arrives.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::os::fd::{AsRawFd, RawFd};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use ipstack::{IpStack, IpStackConfig, IpStackStream};
use tokio::io::unix::AsyncFd;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, Interest, ReadBuf};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::ads::AdList;
use crate::packet::{self, Flow, TCP, UDP};

/// The DNS server address given to apps in the VPN.
pub const FAKE_DNS: Ipv4Addr = Ipv4Addr::new(10, 111, 222, 2);

pub struct Config {
    /// The tunnel's MTU. The tunnel ends inside the phone, so a large MTU is
    /// safe, and fewer, bigger packets mean much less work per byte.
    pub mtu: u16,
    /// Whether any app has its internet cut. If not, the app behind a DNS
    /// question only needs to be looked up when it asks for an ad server.
    pub any_cut: bool,
}

const TCP_IDLE: Duration = Duration::from_secs(2 * 60 * 60);
const UDP_IDLE: Duration = Duration::from_secs(2 * 60);
const DNS_REFRESH: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    Refuse,
    Forward,
    /// The app could not be identified.
    Unknown,
}

pub trait Host {
    /// Which app (Linux uid, or -1) opened this connection, and what to do with it.
    fn classify(&mut self, flow: &Flow) -> (i32, Verdict);
    /// An app (uid, or -1 if unknown) tried to reach an ad server.
    fn ad_blocked(&mut self, uid: i32);
    /// The phone's real DNS servers.
    fn dns_servers(&mut self) -> Vec<IpAddr>;
}

struct Fd(RawFd);

impl AsRawFd for Fd {
    fn as_raw_fd(&self) -> RawFd { self.0 }
}

extern "C" {
    fn read(fd: i32, buf: *mut std::ffi::c_void, n: usize) -> isize;
    fn write(fd: i32, buf: *const std::ffi::c_void, n: usize) -> isize;
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
}

const F_GETFL: i32 = 3;
const F_SETFL: i32 = 4;
const O_NONBLOCK: i32 = 0o4000;

fn set_nonblocking(fd: RawFd) {
    unsafe {
        let flags = fcntl(fd, F_GETFL);
        if flags >= 0 { fcntl(fd, F_SETFL, flags | O_NONBLOCK); }
    }
}

/// Writes one packet to the tunnel. A packet that doesn't fit right now is dropped,
/// as a network would; TCP sends it again.
fn tun_write(fd: RawFd, p: &[u8]) {
    unsafe { write(fd, p.as_ptr() as *const std::ffi::c_void, p.len()) };
}

/// The tunnel as ipstack sees it: packets we choose to forward come in through
/// a channel; what ipstack sends goes straight to the tunnel.
struct StackDevice {
    rx: mpsc::UnboundedReceiver<Vec<u8>>,
    tun: RawFd,
}

impl AsyncRead for StackDevice {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        match self.rx.poll_recv(cx) {
            Poll::Ready(Some(p)) => {
                let n = p.len().min(buf.remaining());
                buf.put_slice(&p[..n]);
                Poll::Ready(Ok(()))
            }
            Poll::Ready(None) => Poll::Ready(Ok(())), // end
            Poll::Pending => Poll::Pending,
        }
    }
}

impl AsyncWrite for StackDevice {
    fn poll_write(self: Pin<&mut Self>, _cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        tun_write(self.tun, buf);
        Poll::Ready(Ok(buf.len()))
    }
    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> { Poll::Ready(Ok(())) }
    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> { Poll::Ready(Ok(())) }
}

struct FlowState {
    verdict: Verdict,
    last: Instant,
}

/// Runs until `stop` becomes readable (its writer was closed) or the tunnel fails.
pub fn run<H: Host>(tun: RawFd, stop: RawFd, cfg: Config, host: H) {
    set_nonblocking(tun);
    set_nonblocking(stop);
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(_) => return,
    };
    let _ = rt.block_on(main_loop(tun, stop, cfg, host));
    // Dropping the runtime closes every forwarded connection.
}

async fn main_loop<H: Host>(tun: RawFd, stop: RawFd, conf: Config, mut host: H) -> io::Result<()> {
    // SAFETY: the caller keeps both descriptors open until `run` returns,
    // and these AsyncFds are dropped before that.
    let tun_fd = unsafe { AsyncFd::register_with_interest(Fd(tun), Interest::READABLE) }
        .map_err(|e| e.into_parts().1)?;
    let stop_fd = unsafe { AsyncFd::register_with_interest(Fd(stop), Interest::READABLE) }
        .map_err(|e| e.into_parts().1)?;

    let (to_stack, stack_rx) = mpsc::unbounded_channel();
    let mut cfg = IpStackConfig::default();
    cfg.mtu_unchecked(conf.mtu);
    cfg.udp_timeout(Duration::from_secs(60));
    let mut stack = IpStack::new(cfg, StackDevice { rx: stack_rx, tun });

    let ads = AdList::new();
    let dns = Arc::new(Mutex::new(Vec::<IpAddr>::new()));
    let mut dns_checked: Option<Instant> = None;
    let mut flows: HashMap<Flow, FlowState> = HashMap::new();
    let mut sweep = tokio::time::interval(Duration::from_secs(60));
    let mut buf = vec![0u8; 65535];
    let mut out = Vec::with_capacity(1500);

    loop {
        tokio::select! {
            _ = stop_fd.readable() => return Ok(()),

            ready = tun_fd.readable() => {
                let mut guard = ready?;
                // Handle a batch, then let replies and new streams run too.
                for _ in 0..64 {
                    let n = unsafe { read(tun, buf.as_mut_ptr() as *mut std::ffi::c_void, buf.len()) };
                    if n < 0 {
                        let e = io::Error::last_os_error();
                        match e.kind() {
                            io::ErrorKind::WouldBlock => { guard.clear_ready(); break; }
                            io::ErrorKind::Interrupted => continue,
                            _ => return Err(e),
                        }
                    }
                    if n == 0 { guard.clear_ready(); break; }
                    let pkt = &buf[..n as usize];

                    let Some(info) = packet::parse(pkt) else {
                        // Not TCP/UDP: refuse ICMP-able things, drop the rest.
                        continue;
                    };
                    let flow = info.flow;
                    let now = Instant::now();

                    // DNS questions (to any server).
                    if flow.proto == UDP && flow.dst.port() == 53 {
                        // With no cut apps, nobody's DNS is refused: skip the
                        // lookup of which app asked unless it is for an ad.
                        let mut uid = None;
                        if conf.any_cut {
                            let (u, v) = host.classify(&flow);
                            if v == Verdict::Refuse {
                                refuse(tun, pkt, &mut out);
                                continue;
                            }
                            uid = Some(u);
                        }
                        let payload = &pkt[info.l4 + 8..info.end];
                        match packet::dns_question(payload) {
                            Some(name) if ads.is_ad(&name) => {
                                let uid = uid.unwrap_or_else(|| host.classify(&flow).0);
                                host.ad_blocked(uid);
                                refuse(tun, pkt, &mut out); // "no such domain"
                            }
                            _ => {
                                if dns_checked.map_or(true, |t| t.elapsed() > DNS_REFRESH) {
                                    *dns.lock().unwrap() = host.dns_servers();
                                    dns_checked = Some(now);
                                }
                                let servers = dns.lock().unwrap().clone();
                                tokio::spawn(forward_dns(tun, flow, payload.to_vec(), servers));
                            }
                        }
                        continue;
                    }

                    let verdict = if flow.proto == TCP {
                        if info.syn {
                            // Our DNS address only answers plain DNS. Refusing the rest
                            // (e.g. Private DNS on port 853) makes Android fall back to
                            // plain DNS, which is where ads are filtered.
                            let v = if flow.dst.ip() == IpAddr::V4(FAKE_DNS) && flow.dst.port() != 53 {
                                Verdict::Refuse
                            } else {
                                host.classify(&flow).1
                            };
                            let v = if v == Verdict::Forward { v } else { Verdict::Refuse };
                            if v == Verdict::Forward {
                                flows.insert(flow, FlowState { verdict: v, last: now });
                            } else {
                                flows.remove(&flow);
                            }
                            v
                        } else {
                            match flows.get_mut(&flow) {
                                Some(f) => { f.last = now; f.verdict }
                                None => Verdict::Refuse,
                            }
                        }
                    } else {
                        match flows.get_mut(&flow) {
                            Some(f) => { f.last = now; f.verdict }
                            None => {
                                let (_, v) = host.classify(&flow);
                                let v = if v == Verdict::Forward { v } else { Verdict::Refuse };
                                flows.insert(flow, FlowState { verdict: v, last: now });
                                v
                            }
                        }
                    };

                    if verdict == Verdict::Forward {
                        let _ = to_stack.send(pkt[..info.end].to_vec());
                    } else {
                        refuse(tun, pkt, &mut out);
                    }
                }
            }

            stream = stack.accept() => {
                match stream {
                    Ok(IpStackStream::Tcp(tcp)) => { tokio::spawn(forward_tcp(tcp, dns.clone())); }
                    Ok(IpStackStream::Udp(udp)) => { tokio::spawn(forward_udp(udp)); }
                    Ok(_) => {}
                    Err(_) => return Ok(()),
                }
            }

            _ = sweep.tick() => {
                flows.retain(|f, s| s.last.elapsed() < if f.proto == TCP { TCP_IDLE } else { UDP_IDLE });
            }
        }
    }
}

fn refuse(tun: RawFd, pkt: &[u8], out: &mut Vec<u8>) {
    out.clear();
    if packet::reply(pkt, out) { tun_write(tun, out); }
}

/// Asks the real DNS servers, one after the other, and hands the answer back.
async fn forward_dns(tun: RawFd, flow: Flow, query: Vec<u8>, mut servers: Vec<IpAddr>) {
    if servers.is_empty() {
        servers = vec![Ipv4Addr::new(8, 8, 8, 8).into(), Ipv4Addr::new(1, 1, 1, 1).into()];
    }
    if query.len() < 2 { return; }
    let mut answer = vec![0u8; 4096];
    for server in servers {
        let bind: SocketAddr = if server.is_ipv4() { "0.0.0.0:0".parse().unwrap() } else { "[::]:0".parse().unwrap() };
        let Ok(sock) = UdpSocket::bind(bind).await else { continue };
        if sock.connect(SocketAddr::new(server, 53)).await.is_err() { continue; }
        if sock.send(&query).await.is_err() { continue; }
        if let Ok(Ok(n)) = timeout(Duration::from_secs(3), sock.recv(&mut answer)).await {
            if n >= 2 && answer[..2] == query[..2] {
                // From the address the app asked, back to the app.
                tun_write(tun, &packet::udp_packet(flow.dst, flow.src, &answer[..n]));
                return;
            }
        }
    }
}

async fn forward_tcp(mut app: ipstack::IpStackTcpStream, dns: Arc<Mutex<Vec<IpAddr>>>) {
    let mut dst = app.peer_addr();
    if dst.ip() == IpAddr::V4(FAKE_DNS) {
        // DNS over TCP (port 53, checked before) to our DNS address: send it
        // to a real DNS server.
        let Some(server) = dns.lock().unwrap().first().copied() else { return };
        dst = SocketAddr::new(server, 53);
    }
    let Ok(Ok(mut net)) = timeout(Duration::from_secs(15), TcpStream::connect(dst)).await else {
        return; // dropping `app` resets the app's connection
    };
    let _ = net.set_nodelay(true);
    // Big buffers: fewer wake-ups and system calls per megabyte.
    let _ = tokio::io::copy_bidirectional_with_sizes(&mut app, &mut net, 64 * 1024, 64 * 1024).await;
    let _ = net.shutdown().await;
    let _ = app.shutdown().await;
}

async fn forward_udp(mut app: ipstack::IpStackUdpStream) {
    let dst = app.peer_addr();
    let bind: SocketAddr = if dst.is_ipv4() { "0.0.0.0:0".parse().unwrap() } else { "[::]:0".parse().unwrap() };
    let Ok(net) = UdpSocket::bind(bind).await else { return };
    if net.connect(dst).await.is_err() { return; }
    // Datagrams are at most one MTU here (ipstack cuts anything longer).
    let mut up = vec![0u8; 4096];
    let mut down = vec![0u8; 4096];
    loop {
        tokio::select! {
            r = app.read(&mut up) => match r {
                Ok(n) if n > 0 => { if net.send(&up[..n]).await.is_err() { return; } }
                _ => return, // idle timeout or closed
            },
            r = net.recv(&mut down) => match r {
                Ok(n) => { if app.write(&down[..n]).await.is_err() { return; } }
                Err(_) => return,
            },
        }
    }
}
