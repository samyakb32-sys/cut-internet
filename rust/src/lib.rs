//! Cut Internet's packet engine, called from Java over JNI (see engine.rs).

pub mod ads;
pub mod engine;
pub mod packet;

use std::net::{IpAddr, SocketAddr};
use std::os::raw::c_int;

use jni::objects::{JClass, JObject, JString, JValue};
use jni::JNIEnv;

use engine::{Host, Verdict};
use packet::Flow;

/// Calls back into the static methods of `com.cutinternet.Native`.
struct JavaHost<'a, 'b> {
    env: JNIEnv<'a>,
    class: JClass<'b>,
}

fn ip_bytes(a: SocketAddr) -> Vec<u8> {
    match a.ip() {
        IpAddr::V4(v) => v.octets().to_vec(),
        IpAddr::V6(v) => v.octets().to_vec(),
    }
}

impl Host for JavaHost<'_, '_> {
    fn classify(&mut self, flow: &Flow) -> (i32, Verdict) {
        let class = &self.class;
        let r: jni::errors::Result<i64> = self.env.with_local_frame(4, |env| {
            let src = env.byte_array_from_slice(&ip_bytes(flow.src))?;
            let dst = env.byte_array_from_slice(&ip_bytes(flow.dst))?;
            env.call_static_method(
                class,
                "classify",
                "(I[BI[BI)J",
                &[
                    JValue::Int(flow.proto as i32),
                    JValue::Object(&JObject::from(src)),
                    JValue::Int(flow.src.port() as i32),
                    JValue::Object(&JObject::from(dst)),
                    JValue::Int(flow.dst.port() as i32),
                ],
            )?
            .j()
        });
        match r {
            Ok(v) => {
                let uid = (v >> 8) as i32;
                let verdict = match v & 0xFF {
                    1 => Verdict::Forward,
                    2 => Verdict::Unknown,
                    _ => Verdict::Refuse,
                };
                (uid, verdict)
            }
            Err(_) => {
                let _ = self.env.exception_clear();
                (-1, Verdict::Refuse)
            }
        }
    }

    fn ad_blocked(&mut self, uid: i32) {
        if self.env.call_static_method(&self.class, "onAd", "(I)V", &[JValue::Int(uid)]).is_err() {
            let _ = self.env.exception_clear();
        }
    }

    fn dns_servers(&mut self) -> Vec<IpAddr> {
        let class = &self.class;
        let r: jni::errors::Result<String> = self.env.with_local_frame(2, |env| {
            let s = env.call_static_method(class, "dnsServers", "()Ljava/lang/String;", &[])?.l()?;
            if s.is_null() { return Ok(String::new()); }
            let s = JString::from(s);
            let v: String = env.get_string(&s)?.into();
            Ok(v)
        });
        match r {
            Ok(s) => s.split(',').filter_map(|x| x.trim().parse().ok()).collect(),
            Err(_) => {
                let _ = self.env.exception_clear();
                Vec::new()
            }
        }
    }
}

/// `static native void Native.run(int tunFd, int stopFd, int mtu, boolean anyCut)`:
/// blocks until the writing end of the stop pipe is closed or the tunnel goes away.
#[no_mangle]
pub extern "system" fn Java_com_cutinternet_Native_run(
    env: JNIEnv,
    class: JClass,
    tun: c_int,
    stop: c_int,
    mtu: c_int,
    any_cut: jni::sys::jboolean,
) {
    let cfg = engine::Config { mtu: mtu.clamp(1280, 65535) as u16, any_cut: any_cut != 0 };
    engine::run(tun, stop, cfg, JavaHost { env, class });
}
