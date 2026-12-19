//! Reading and building raw IPv4/IPv6 packets.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

pub const TCP: u8 = 6;
pub const UDP: u8 = 17;
const ICMP: u8 = 1;
const ICMP6: u8 = 58;

/// The connection a TCP or UDP packet belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Flow {
    pub proto: u8,
    /// The app's side.
    pub src: SocketAddr,
    /// The internet side.
    pub dst: SocketAddr,
}

/// What a packet is, for the engine.
pub struct Info {
    pub flow: Flow,
    /// TCP SYN without ACK: a new connection.
    pub syn: bool,
    /// Where the TCP/UDP header starts.
    pub l4: usize,
    /// Where the packet really ends (IP total length).
    pub end: usize,
}

pub fn parse(p: &[u8]) -> Option<Info> {
    let (proto, l4, end, src, dst): (u8, usize, usize, IpAddr, IpAddr) = match p.first()? >> 4 {
        4 => {
            if p.len() < 20 { return None; }
            let ihl = ((p[0] & 0xF) as usize) * 4;
            let total = u16at(p, 2) as usize;
            if ihl < 20 || total < ihl || total > p.len() { return None; }
            if u16at(p, 6) & 0x1FFF != 0 { return None; } // not the first fragment
            let s: [u8; 4] = p[12..16].try_into().ok()?;
            let d: [u8; 4] = p[16..20].try_into().ok()?;
            (p[9], ihl, total, Ipv4Addr::from(s).into(), Ipv4Addr::from(d).into())
        }
        6 => {
            if p.len() < 40 { return None; }
            let total = 40 + u16at(p, 4) as usize;
            if total > p.len() { return None; }
            let s: [u8; 16] = p[8..24].try_into().ok()?;
            let d: [u8; 16] = p[24..40].try_into().ok()?;
            (p[6], 40, total, Ipv6Addr::from(s).into(), Ipv6Addr::from(d).into())
        }
        _ => return None,
    };
    let need = match proto { TCP => 20, UDP => 8, _ => return None };
    if end < l4 + need { return None; }
    let sport = u16at(p, l4);
    let dport = u16at(p, l4 + 2);
    let syn = proto == TCP && p[l4 + 13] & 0x12 == 0x02;
    Some(Info {
        flow: Flow { proto, src: SocketAddr::new(src, sport), dst: SocketAddr::new(dst, dport) },
        syn,
        l4,
        end,
    })
}

/// The name asked for in a DNS query (lowercase, no trailing dot).
pub fn dns_question(d: &[u8]) -> Option<String> {
    if d.len() < 12 || d[2] & 0x80 != 0 || u16at(d, 4) != 1 { return None; }
    let mut name = String::new();
    let mut i = 12;
    loop {
        let l = *d.get(i)? as usize;
        if l == 0 { break; }
        if l & 0xC0 != 0 { return None; }
        let label = d.get(i + 1..i + 1 + l)?;
        if !name.is_empty() { name.push('.'); }
        for &c in label { name.push((c as char).to_ascii_lowercase()); }
        i += l + 1;
    }
    Some(name)
}

/// A UDP packet from `src` to `dst` carrying `payload`.
pub fn udp_packet(src: SocketAddr, dst: SocketAddr, payload: &[u8]) -> Vec<u8> {
    let mut l4 = vec![0u8; 8 + payload.len()];
    l4[0..2].copy_from_slice(&src.port().to_be_bytes());
    l4[2..4].copy_from_slice(&dst.port().to_be_bytes());
    let len = l4.len() as u16;
    l4[4..6].copy_from_slice(&len.to_be_bytes());
    l4[8..].copy_from_slice(payload);
    let mut out = Vec::new();
    match (src.ip(), dst.ip()) {
        (IpAddr::V4(s), IpAddr::V4(d)) => { ip(false, &s.octets(), &d.octets(), UDP, &l4, &mut out); }
        (s, d) => { ip(true, &as_v6(s).octets(), &as_v6(d).octets(), UDP, &l4, &mut out); }
    }
    out
}

fn as_v6(a: IpAddr) -> Ipv6Addr {
    match a { IpAddr::V4(x) => x.to_ipv6_mapped(), IpAddr::V6(x) => x }
}

/// Writes the refusal for packet `p` into `out`; false means drop it silently.
pub fn reply(p: &[u8], out: &mut Vec<u8>) -> bool {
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
    fn parse_finds_new_tcp_connections() {
        let mut p = vec![0u8; 40];
        p[0] = 0x45; p[3] = 40; p[9] = TCP; p[32] = 0x50;
        p[12..16].copy_from_slice(&[10, 0, 0, 1]);
        p[16..20].copy_from_slice(&[1, 2, 3, 4]);
        p[20..22].copy_from_slice(&40000u16.to_be_bytes());
        p[22..24].copy_from_slice(&443u16.to_be_bytes());
        p[33] = 0x02;
        let i = parse(&p).unwrap();
        assert!(i.syn);
        assert_eq!(i.flow.src, "10.0.0.1:40000".parse().unwrap());
        assert_eq!(i.flow.dst, "1.2.3.4:443".parse().unwrap());
        p[33] = 0x12;
        assert!(!parse(&p).unwrap().syn);
    }

    #[test]
    fn dns_question_and_udp_packet() {
        let q: &[u8] = &[0xAB, 0xCD, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0,
            3, b'A', b'd', b's', 3, b'c', b'o', b'm', 0, 0, 1, 0, 1];
        assert_eq!(dns_question(q).as_deref(), Some("ads.com"));
        let pkt = udp_packet("10.111.222.2:53".parse().unwrap(), "10.0.0.1:5555".parse().unwrap(), q);
        let i = parse(&pkt).unwrap();
        assert_eq!(i.flow.proto, UDP);
        assert_eq!(i.flow.src.port(), 53);
        assert!(valid(&pkt[..20]));
        let pseudo = words(&pkt[12..20]) + (pkt.len() - 20) as u64 + UDP as u64;
        assert_eq!(checksum(&pkt[20..], pseudo), 0);
    }

    #[test]
    fn rst_is_ignored() {
        let mut p = vec![0u8; 40];
        p[0] = 0x45; p[3] = 40; p[9] = TCP; p[32] = 0x50; p[33] = 0x04;
        assert!(!reply(&p, &mut Vec::new()));
    }
}
