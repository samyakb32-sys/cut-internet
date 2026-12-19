//! Like linux_tunnel, but the engine's callbacks go through a real JVM and the
//! same JNI code the app uses (tests/jni/com/cutinternet/Native.java).
//! Usage: jni_tunnel <tun-name> <classpath>

use std::ffi::c_void;
use std::os::raw::{c_char, c_int, c_short, c_ulong};

use jni::{InitArgsBuilder, JavaVM};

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

fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "ct0".into());
    let cp = std::env::args().nth(2).expect("classpath");
    let fd = unsafe { open(b"/dev/net/tun\0".as_ptr() as *const c_char, 2) };
    assert!(fd >= 0, "open /dev/net/tun");
    let mut req = IfReq { name: [0; 16], flags: 0x0001 | 0x1000, _pad: [0; 22] };
    req.name[..name.len()].copy_from_slice(name.as_bytes());
    assert!(unsafe { ioctl(fd, 0x400454ca, &mut req as *mut IfReq as *mut c_void) } >= 0);
    let mut p = [0 as c_int; 2];
    unsafe { pipe(p.as_mut_ptr()) };

    let args = InitArgsBuilder::new().option(format!("-Djava.class.path={cp}")).build().unwrap();
    let jvm = JavaVM::new(args).unwrap();
    let mut env = jvm.attach_current_thread().unwrap();
    let class = env.find_class("com/cutinternet/Native").unwrap();
    eprintln!("engine (via JNI) running on {name}");
    // Same entry point the app calls.
    let mtu = std::env::var("MTU").ok().and_then(|m| m.parse().ok()).unwrap_or(1500);
    cutnet::Java_com_cutinternet_Native_run(unsafe { env.unsafe_clone() }, class, fd, p[0], mtu, 1);
}
