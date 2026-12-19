//! Runs the engine on a Linux tun device, for testing without a phone.
//! See tests/linux-tunnel-test.sh. Rules for this test host:
//!  - every connection comes from "app" uid 1000;
//!  - connections to port 81 are refused (as for a cut app), the rest forwarded.

use std::ffi::c_void;
use std::net::IpAddr;
use std::os::raw::{c_char, c_int, c_short, c_ulong};

use cutnet::engine::{self, Host, Verdict};
use cutnet::packet::Flow;

extern "C" {
    fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    fn ioctl(fd: c_int, req: c_ulong, ...) -> c_int;
    fn pipe(fds: *mut c_int) -> c_int;
}

#[repr(C)]
struct IfReq {
    name: [u8; 16],
    flags: c_short,
    _pad: [u8; 22],
}

struct TestHost {
    dns: Vec<IpAddr>,
}

impl Host for TestHost {
    fn classify(&mut self, flow: &Flow) -> (i32, Verdict) {
        let v = if flow.dst.port() == 81 { Verdict::Refuse } else { Verdict::Forward };
        if std::env::var_os("QUIET").is_none() {
            eprintln!("classify {:?} {} -> {} : {:?}", flow.proto, flow.src, flow.dst, v);
        }
        (1000, v)
    }
    fn ad_blocked(&mut self, uid: i32) {
        eprintln!("AD BLOCKED for uid {uid}");
    }
    fn dns_servers(&mut self) -> Vec<IpAddr> {
        self.dns.clone()
    }
}

fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "ct0".into());
    let dns: Vec<IpAddr> = std::env::var("TEST_DNS").unwrap_or_default()
        .split(',').filter_map(|s| s.parse().ok()).collect();
    let fd = unsafe { open(b"/dev/net/tun\0".as_ptr() as *const c_char, 2) };
    assert!(fd >= 0, "open /dev/net/tun");
    let mut req = IfReq { name: [0; 16], flags: 0x0001 | 0x1000, _pad: [0; 22] }; // IFF_TUN | IFF_NO_PI
    req.name[..name.len()].copy_from_slice(name.as_bytes());
    let r = unsafe { ioctl(fd, 0x400454ca, &mut req as *mut IfReq as *mut c_void) }; // TUNSETIFF
    assert!(r >= 0, "TUNSETIFF: {}", std::io::Error::last_os_error());
    let mut p = [0 as c_int; 2];
    unsafe { pipe(p.as_mut_ptr()) };
    eprintln!("engine running on {name}");
    let mtu = std::env::var("MTU").ok().and_then(|m| m.parse().ok()).unwrap_or(1500);
    let any_cut = std::env::var("ANY_CUT").map_or(true, |v| v != "0");
    let cfg = engine::Config { mtu, any_cut };
    engine::run(fd, p[0], cfg, TestHost { dns }); // runs until killed
}
