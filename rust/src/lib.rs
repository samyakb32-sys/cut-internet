//! Packet loop for Cut Internet, called from Java over JNI.
//!
//! Every packet a blocked app sends lands in the VPN tunnel. We answer each one
//! with an instant refusal so the app gives up at once instead of timing out:
//!  - TCP          -> TCP reset (connection refused)
//!  - DNS (UDP 53) -> "no such domain"
//!  - other UDP    -> ICMP "port unreachable"
//!
//! New connection attempts (a TCP SYN, or a UDP datagram) are handed back to
//! Java before they are refused, so Java can find out which app made them and
//! count it. The thread sleeps in poll() until a packet arrives or Java closes
//! the stop pipe: nothing runs while the blocked apps are quiet.

use std::ffi::c_void;
use std::os::raw::{c_int, c_short, c_ulong};

use jni::objects::{JByteArray, JClass};
use jni::sys::jint;
use jni::JNIEnv;

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: c_short,
    revents: c_short,
}

extern "C" {
    fn poll(fds: *mut PollFd, n: c_ulong, timeout: c_int) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, n: usize) -> isize;
    fn write(fd: c_int, buf: *const c_void, n: usize) -> isize;
}

const POLLIN: c_short = 0x1;
const POLLERR: c_short = 0x8;
const POLLHUP: c_short = 0x10;
const POLLNVAL: c_short = 0x20;
const EINTR: i32 = 4;
const EAGAIN: i32 = 11;

const TCP: u8 = 6;
const UDP: u8 = 17;
const ICMP: u8 = 1;
const ICMP6: u8 = 58;

/// Size of the attempt header put before the reply in `out`:
/// [0] protocol, [1] IP version, [2..4] app port, [4..6] remote port,
/// [6..22] app address, [22..38] remote address (IPv4 uses the first 4 bytes).
const HDR: usize = 38;

/// `int Native.next(int tunFd, int stopFd, byte[] out)`
///
/// Refuses packets until it meets a new connection attempt. It then fills `out`
/// with the attempt header followed by the refusal packet, and returns the
/// number of bytes used; Java looks up the app, then writes `out[38..n]` to
/// the tunnel. Returns -1 once the stop pipe is closed or the tunnel is gone.
#[no_mangle]
pub extern "system" fn Java_com_cutinternet_Native_next(
    env: JNIEnv,
    _class: JClass,
    tun: jint,
    stop: jint,
    out: JByteArray,
) -> jint {
    let cap = match env.get_array_length(&out) {
        Ok(n) => n as usize,
        Err(_) => return -1,
    };
    let mut fds = [
        PollFd { fd: tun, events: POLLIN, revents: 0 },
        PollFd { fd: stop, events: POLLIN, revents: 0 },
    ];
    let mut buf = vec![0u8; 65535];
    let mut rep = Vec::with_capacity(1500);
    loop {
        // Drain everything that is waiting.
        loop {
            let n = unsafe { read(tun, buf.as_mut_ptr() as *mut c_void, buf.len()) };
            if n <= 0 {
                if n < 0 && !matches!(errno(), EAGAIN | EINTR) { return -1; }
                break;
            }
            let pkt = &buf[..n as usize];
            rep.clear();
            if !reply(pkt, &mut rep) { continue; }
            match attempt(pkt) {
                Some(h) if HDR + rep.len() <= cap => {
                    let mut msg = Vec::with_capacity(HDR + rep.len());
                    msg.extend_from_slice(&h);
                    msg.extend_from_slice(&rep);
                    let bytes = unsafe {
                        std::slice::from_raw_parts(msg.as_ptr() as *const i8, msg.len())
                    };
                    if env.set_byte_array_region(&out, 0, bytes).is_err() { return -1; }
                    return msg.len() as jint;
                }
                _ => unsafe {
                    write(tun, rep.as_ptr() as *const c_void, rep.len());
                },
            }
        }

        fds[0].revents = 0;
        fds[1].revents = 0;
        let r = unsafe { poll(fds.as_mut_ptr(), 2, -1) };
        if r < 0 {
            if errno() == EINTR { continue; }
            return -1;
        }
        if fds[1].revents != 0 { return -1; } // stop requested
        if fds[0].revents & (POLLERR | POLLHUP | POLLNVAL) != 0 { return -1; }
    }
}

/// The attempt header for a new connection attempt (TCP SYN or any UDP), else None.
fn attempt(p: &[u8]) -> Option<[u8; HDR]> {
    let (v6, proto, off, src, dst) = match p.first()? >> 4 {
        4 => {
            let ihl = ((p[0] & 0xF) as usize) * 4;
            (false, *p.get(9)?, ihl, p.get(12..16)?, p.get(16..20)?)
        }
        6 => (true, *p.get(6)?, 40, p.get(8..24)?, p.get(24..40)?),
        _ => return None,
    };
    let ports = p.get(off..off + 4)?;
    match proto {
        TCP if *p.get(off + 13)? & 0x12 == 0x02 => {} // SYN without ACK
        UDP => {}
        _ => return None,
    }
    let mut h = [0u8; HDR];
    h[0] = proto;
    h[1] = if v6 { 6 } else { 4 };
    h[2..6].copy_from_slice(ports);
    h[6..6 + src.len()].copy_from_slice(src);
    h[22..22 + dst.len()].copy_from_slice(dst);
    Some(h)
}

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// Writes the refusal for packet `p` into `out`; false means drop it silently.
fn reply(p: &[u8], out: &mut Vec<u8>) -> bool {
    match p.first().map(|b| b >> 4) {
        Some(4) => v4(p, out),
        Some(6) => v6(p, out),
        _ => false,
    }
}

fn v4(p: &[u8], out: &mut Vec<u8>) -> bool {
    if p.len() < 20 { return false; }
    let ihl = ((p[0] & 0xF) as usize) * 4;
    let total = u16at(p, 2) as usize;
    if ihl < 20 || total < ihl || total > p.len() { return false; }
    if u16at(p, 6) & 0x1FFF != 0 { return false; } // not the first fragment
    let (src, dst) = (&p[12..16], &p[16..20]);
    let l4 = &p[ihl..total];
    let mut seg = [0u8; 20];
    match p[9] {
        TCP => tcp_reset(l4, &mut seg) && ip(false, dst, src, TCP, &seg, out),
        UDP => {
            if let Some(dns) = dns_no_such_domain(l4) {
                return ip(false, dst, src, UDP, &dns, out);
            }
            // ICMP type 3 code 3: original IP header + 8 bytes of its payload.
            let quote = total.min(ihl + 8);
            let mut icmp = vec![0u8; 8 + quote];
            icmp[0] = 3;
            icmp[1] = 3;
            icmp[8..].copy_from_slice(&p[..quote]);
            ip(false, dst, src, ICMP, &icmp, out)
        }
        _ => false,
    }
}

fn v6(p: &[u8], out: &mut Vec<u8>) -> bool {
    if p.len() < 40 { return false; }
    let total = 40 + u16at(p, 4) as usize;
    if total > p.len() { return false; }
    let (src, dst) = (&p[8..24], &p[24..40]);
    let l4 = &p[40..total];
    let mut seg = [0u8; 20];
    match p[6] {
        TCP => tcp_reset(l4, &mut seg) && ip(true, dst, src, TCP, &seg, out),
        UDP => {
            if let Some(dns) = dns_no_such_domain(l4) {
                return ip(true, dst, src, UDP, &dns, out);
            }
            // ICMPv6 type 1 code 4, quoting as much as fits in 1280 bytes.
            let quote = total.min(1280 - 40 - 8);
            let mut icmp = vec![0u8; 8 + quote];
            icmp[0] = 1;
            icmp[1] = 4;
            icmp[8..].copy_from_slice(&p[..quote]);
            ip(true, dst, src, ICMP6, &icmp, out)
        }
        _ => false,
    }
}

/// TCP reset answering segment `s`, per RFC 793. Checksum is filled in by `ip`.
fn tcp_reset(s: &[u8], t: &mut [u8; 20]) -> bool {
    if s.len() < 20 { return false; }
    let flags = s[13];
    if flags & 0x04 != 0 { return false; } // never answer a reset
    let hdr = ((s[12] >> 4) as usize) * 4;
    if hdr < 20 || hdr > s.len() { return false; }
    let data = (s.len() - hdr) as u32;
    let (syn, fin, ack) = (flags & 0x02 != 0, flags & 0x01 != 0, flags & 0x10 != 0);

    t[0..2].copy_from_slice(&s[2..4]); // our src port = their dst port
    t[2..4].copy_from_slice(&s[0..2]); // our dst port = their src port
    if ack {
        t[4..8].copy_from_slice(&s[8..12]); // seq = their ack
        t[13] = 0x04; // RST
    } else {
        let seq = u32::from_be_bytes([s[4], s[5], s[6], s[7]]);
        let a = seq.wrapping_add(data + syn as u32 + fin as u32);
        t[8..12].copy_from_slice(&a.to_be_bytes());
        t[13] = 0x14; // RST + ACK
    }
    t[12] = 0x50; // header length 20
    true
}

/// "No such domain" answer if UDP datagram `u` is a DNS query.
fn dns_no_such_domain(u: &[u8]) -> Option<Vec<u8>> {
    if u.len() < 8 + 12 || u16at(u, 2) != 53 { return None; }
    let d = &u[8..];
    if d[2] & 0x80 != 0 || u16at(d, 4) != 1 { return None; } // a response, or not one question
    let mut i = 12;
    loop {
        let l = *d.get(i)? as usize;
        if l == 0 { i += 1; break; }
        if l & 0xC0 != 0 { return None; }
        i += l + 1;
    }
    i += 4; // type + class
    if i > d.len() { return None; }

    let mut r = vec![0u8; 8 + i];
    r[0..2].copy_from_slice(&u[2..4]); // from port 53
    r[2..4].copy_from_slice(&u[0..2]); // back to their port
    r[4..6].copy_from_slice(&((8 + i) as u16).to_be_bytes());
    r[8..].copy_from_slice(&d[..i]);
    r[8 + 2] = d[2] | 0x80; // response; keeps id, opcode, RD
    r[8 + 3] = 0x83;        // RA, NXDOMAIN
    r[8 + 6..8 + 12].fill(0); // no answer / authority / additional records
    Some(r)
}

/// Wraps an L4 payload in an IPv4/IPv6 header into `out`, with checksums.
fn ip(v6: bool, src: &[u8], dst: &[u8], proto: u8, l4: &[u8], out: &mut Vec<u8>) -> bool {
    let h = if v6 { 40 } else { 20 };
    out.resize(h + l4.len(), 0);
    if v6 {
        out[0] = 0x60;
        out[4..6].copy_from_slice(&(l4.len() as u16).to_be_bytes());
        out[6] = proto;
        out[7] = 64;
        out[8..24].copy_from_slice(src);
        out[24..40].copy_from_slice(dst);
    } else {
        out[0] = 0x45;
        let total = (h + l4.len()) as u16;
        out[2..4].copy_from_slice(&total.to_be_bytes());
        out[8] = 64;
        out[9] = proto;
        out[12..16].copy_from_slice(src);
        out[16..20].copy_from_slice(dst);
        let cs = checksum(&out[..20], 0);
        out[10..12].copy_from_slice(&cs.to_be_bytes());
    }
    out[h..].copy_from_slice(l4);

    let pseudo = if proto == ICMP {
        0 // IPv4 ICMP has no pseudo-header
    } else {
        let len = l4.len() as u64;
        words(src) + words(dst) + (len >> 16) + (len & 0xFFFF) + proto as u64
    };
    let mut cs = checksum(&out[h..], pseudo);
    if proto == UDP && cs == 0 { cs = 0xFFFF; }
    let at = h + match proto { TCP => 16, UDP => 6, _ => 2 };
    out[at..at + 2].copy_from_slice(&cs.to_be_bytes());
    true
}

fn words(b: &[u8]) -> u64 {
    let mut sum = 0u64;
    let mut c = b.chunks_exact(2);
    for w in &mut c { sum += u16::from_be_bytes([w[0], w[1]]) as u64; }
    if let [last] = c.remainder() { sum += (*last as u64) << 8; }
    sum
}

fn checksum(b: &[u8], initial: u64) -> u16 {
    let mut sum = initial + words(b);
    while sum >> 16 != 0 { sum = (sum & 0xFFFF) + (sum >> 16); }
    !(sum as u16)
}

fn u16at(b: &[u8], i: usize) -> u16 {
    u16::from_be_bytes([b[i], b[i + 1]])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid(b: &[u8]) -> bool { checksum(b, 0) == 0 }

    #[test]
    fn tcp_syn_gets_rst_ack() {
        // IPv4 TCP SYN 10.0.0.1:40000 -> 1.2.3.4:443, seq 1000
        let mut p = vec![0u8; 40];
        p[0] = 0x45; p[3] = 40; p[8] = 64; p[9] = TCP;
        p[12..16].copy_from_slice(&[10, 0, 0, 1]);
        p[16..20].copy_from_slice(&[1, 2, 3, 4]);
        p[20..22].copy_from_slice(&40000u16.to_be_bytes());
        p[22..24].copy_from_slice(&443u16.to_be_bytes());
        p[24..28].copy_from_slice(&1000u32.to_be_bytes());
        p[32] = 0x50; p[33] = 0x02;
        let mut out = Vec::new();
        assert!(reply(&p, &mut out));
        assert_eq!(&out[12..16], &[1, 2, 3, 4]);
        assert!(valid(&out[..20]));
        assert_eq!(u16at(&out, 20), 443);
        assert_eq!(u16at(&out, 22), 40000);
        assert_eq!(&out[28..32], &1001u32.to_be_bytes());
        assert_eq!(out[33], 0x14);
        let pseudo = words(&out[12..20]) + 20 + TCP as u64;
        assert_eq!(checksum(&out[20..], pseudo), 0);
    }

    #[test]
    fn dns_gets_nxdomain() {
        let q: &[u8] = &[0xAB, 0xCD, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 1,
            3, b'a', b'd', b's', 3, b'c', b'o', b'm', 0, 0, 1, 0, 1,
            0, 0, 41, 16, 0, 0, 0, 0, 0, 0, 0]; // + EDNS OPT record
        let mut p = vec![0u8; 28 + q.len()];
        p[0] = 0x45; let n = p.len() as u16; p[2..4].copy_from_slice(&n.to_be_bytes()); p[9] = UDP;
        p[12..16].copy_from_slice(&[10, 0, 0, 1]);
        p[16..20].copy_from_slice(&[10, 111, 222, 2]);
        p[20..22].copy_from_slice(&5555u16.to_be_bytes());
        p[22..24].copy_from_slice(&53u16.to_be_bytes());
        p[24..26].copy_from_slice(&((8 + q.len()) as u16).to_be_bytes());
        p[28..].copy_from_slice(q);
        let mut out = Vec::new();
        assert!(reply(&p, &mut out));
        let d = &out[28..];
        assert_eq!(&d[0..2], &[0xAB, 0xCD]);
        assert_eq!(d[3] & 0x0F, 3);
        assert_eq!(&d[10..12], &[0, 0]); // EDNS record dropped
        assert_eq!(d.len(), 25);
        let pseudo = words(&out[12..20]) + (out.len() - 20) as u64 + UDP as u64;
        assert_eq!(checksum(&out[20..], pseudo), 0);
    }

    #[test]
    fn udp_gets_icmp_unreachable() {
        let mut p = vec![0u8; 30];
        p[0] = 0x45; p[3] = 30; p[9] = UDP;
        p[20..22].copy_from_slice(&5000u16.to_be_bytes());
        p[22..24].copy_from_slice(&443u16.to_be_bytes());
        let mut out = Vec::new();
        assert!(reply(&p, &mut out));
        assert_eq!(out[9], ICMP);
        assert_eq!((out[20], out[21]), (3, 3));
        assert!(valid(&out[20..]));
    }

    #[test]
    fn syn_is_an_attempt_but_ack_is_not() {
        let mut p = vec![0u8; 40];
        p[0] = 0x45; p[3] = 40; p[9] = TCP; p[32] = 0x50;
        p[12..16].copy_from_slice(&[10, 0, 0, 1]);
        p[16..20].copy_from_slice(&[1, 2, 3, 4]);
        p[20..22].copy_from_slice(&40000u16.to_be_bytes());
        p[22..24].copy_from_slice(&443u16.to_be_bytes());
        p[33] = 0x02;
        let h = attempt(&p).unwrap();
        assert_eq!((h[0], h[1]), (TCP, 4));
        assert_eq!(u16at(&h, 2), 40000);
        assert_eq!(u16at(&h, 4), 443);
        assert_eq!(&h[6..10], &[10, 0, 0, 1]);
        assert_eq!(&h[22..26], &[1, 2, 3, 4]);
        p[33] = 0x12;
        assert!(attempt(&p).is_none());
    }

    #[test]
    fn rst_is_ignored() {
        let mut p = vec![0u8; 40];
        p[0] = 0x45; p[3] = 40; p[9] = TCP; p[32] = 0x50; p[33] = 0x04;
        assert!(!reply(&p, &mut Vec::new()));
    }
}
