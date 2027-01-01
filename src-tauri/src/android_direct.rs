//! Android per-socket fallback. Read an existing network snapshot once per
//! lookup. Never request a new network or change the process default.
#[cfg(target_os = "android")]
pub(crate) use platform::{select, Adapter};

#[derive(Clone, Copy, Default)]
struct Transports {
    wifi: bool,
    ethernet: bool,
    cellular: bool,
}

struct Candidate {
    handle: u64,
    link: Transports,
    unmetered: bool,
}

fn choose(vpn: Transports, networks: &[Candidate]) -> Option<u64> {
    // Public VPN capabilities can report several underlying transport types,
    // or none. Never assume a standby mobile connection is the active uplink.
    let matches = |n: &Candidate| {
        if n.link.cellular {
            vpn.cellular && !vpn.wifi && !vpn.ethernet
        } else if vpn.wifi || vpn.ethernet || vpn.cellular {
            (vpn.wifi && n.link.wifi) || (vpn.ethernet && n.link.ethernet)
        } else {
            n.unmetered && (n.link.wifi || n.link.ethernet)
        }
    };
    for unmetered in [true, false] {
        // Handle 0 would remove the binding. Refuse ambiguous choices (e.g.
        // two active SIMs) instead of relying on getAllNetworks ordering.
        let mut eligible = networks
            .iter()
            .filter(|n| n.handle != 0 && n.unmetered == unmetered && matches(n));
        if let Some(best) = eligible.next() {
            return eligible.next().is_none().then_some(best.handle);
        }
    }
    None
}

#[cfg(target_os = "android")]
mod platform {
    use super::{choose, Candidate, Transports};
    use jni::{
        errors::Result as JniResult,
        objects::{JObject, JObjectArray, JValue},
        JNIEnv, JavaVM,
    };
    use std::{net::SocketAddrV4, os::fd::AsRawFd};
    use tokio::net::{TcpSocket, TcpStream};

    // android.net.NetworkCapabilities, available on minSdk 24.
    const CELLULAR: i32 = 0;
    const WIFI: i32 = 1;
    const ETHERNET: i32 = 3;
    const VPN: i32 = 4;
    const NOT_METERED: i32 = 11;
    const INTERNET: i32 = 12;
    const NOT_RESTRICTED: i32 = 13;
    const NOT_VPN: i32 = 15;
    const VALIDATED: i32 = 16;

    #[link(name = "android")]
    unsafe extern "C" {
        // <android/multinetwork.h>, API 23+. net_handle_t is uint64_t.
        fn android_setsocknetwork(network: u64, fd: i32) -> i32;
    }

    #[derive(Clone, Copy)]
    pub(crate) struct Adapter(u64);

    impl Adapter {
        pub(crate) async fn connect(self, addr: SocketAddrV4) -> anyhow::Result<TcpStream> {
            let socket = TcpSocket::new_v4()?;
            // SAFETY: the socket owns this unconnected fd for the entire call.
            // Android enforces VPN and app policy. Never connect on failure.
            if unsafe { android_setsocknetwork(self.0, socket.as_raw_fd()) } != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            Ok(socket.connect(addr.into()).await?)
        }
    }

    fn capabilities<'a>(
        env: &mut JNIEnv<'a>,
        manager: &JObject,
        network: &JObject,
    ) -> JniResult<JObject<'a>> {
        env.call_method(
            manager,
            "getNetworkCapabilities",
            "(Landroid/net/Network;)Landroid/net/NetworkCapabilities;",
            &[JValue::Object(network)],
        )?
        .l()
    }

    fn has(env: &mut JNIEnv, caps: &JObject, method: &str, value: i32) -> JniResult<bool> {
        env.call_method(caps, method, "(I)Z", &[JValue::Int(value)])?
            .z()
    }

    fn transports(env: &mut JNIEnv, caps: &JObject) -> JniResult<Transports> {
        Ok(Transports {
            wifi: has(env, caps, "hasTransport", WIFI)?,
            ethernet: has(env, caps, "hasTransport", ETHERNET)?,
            cellular: has(env, caps, "hasTransport", CELLULAR)?,
        })
    }

    fn inspect(env: &mut JNIEnv, context: &JObject) -> JniResult<Result<Adapter, &'static str>> {
        let service = env.new_string("connectivity")?;
        let manager = env
            .call_method(
                context,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[JValue::Object(&service)],
            )?
            .l()?;
        let active = env
            .call_method(&manager, "getActiveNetwork", "()Landroid/net/Network;", &[])?
            .l()?;
        if active.is_null() {
            return Ok(Err("Android 当前没有可用的默认网络"));
        }
        let caps = capabilities(env, &manager, &active)?;
        if caps.is_null() || !has(env, &caps, "hasTransport", VPN)? {
            return Ok(Err("Android 默认网络未检测到 VPN，未尝试直连"));
        }
        let vpn = transports(env, &caps)?;
        let all = JObjectArray::from(
            env.call_method(&manager, "getAllNetworks", "()[Landroid/net/Network;", &[])?
                .l()?,
        );
        let mut networks = Vec::new();
        for i in 0..env.get_array_length(&all)? {
            let network = env.get_object_array_element(&all, i)?;
            let network = env.auto_local(network);
            let caps = capabilities(env, &manager, &network)?;
            let caps = env.auto_local(caps);
            if caps.is_null()
                || has(env, &caps, "hasTransport", VPN)?
                || !has(env, &caps, "hasCapability", NOT_VPN)?
                || !has(env, &caps, "hasCapability", NOT_RESTRICTED)?
                || !has(env, &caps, "hasCapability", INTERNET)?
                || !has(env, &caps, "hasCapability", VALIDATED)?
            {
                continue;
            }
            networks.push(Candidate {
                handle: env
                    .call_method(&network, "getNetworkHandle", "()J", &[])?
                    .j()? as u64,
                link: transports(env, &caps)?,
                unmetered: has(env, &caps, "hasCapability", NOT_METERED)?,
            });
        }
        Ok(choose(vpn, &networks)
            .map(Adapter)
            .ok_or("Android 无法确定可直连的底层网络，未切换网络"))
    }

    pub(crate) fn select() -> Result<Adapter, &'static str> {
        const ERROR: &str = "Android 无法读取网络状态，未尝试直连";
        let app = ndk_context::android_context();
        // SAFETY: Tauri/tao initializes ndk-context with the application's
        // JavaVM and holds a global Context reference for the app lifetime.
        let vm = unsafe { JavaVM::from_raw(app.vm().cast()) }.map_err(|_| ERROR)?;
        let mut env = vm.attach_current_thread().map_err(|_| ERROR)?;
        let raw: jni::sys::jobject = app.context().cast();
        // SAFETY: JObject is repr(transparent) over jobject. Borrow the global
        // reference without claiming ownership or deleting it as a local ref.
        let context = unsafe { &*std::ptr::from_ref(&raw).cast::<JObject<'static>>() };
        env.with_local_frame(16, |env| inspect(env, context))
            .map_err(|_| {
                // Clear any SecurityException before returning the worker to Tokio.
                let _ = env.exception_clear();
                ERROR
            })?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_use_mobile_when_the_vpn_reports_cellular_alone() {
        let wifi = Transports {
            wifi: true,
            ..Default::default()
        };
        let mobile = Transports {
            cellular: true,
            ..Default::default()
        };
        let both = Transports {
            cellular: true,
            ..wifi
        };
        let networks = [
            Candidate {
                handle: 1,
                link: mobile,
                unmetered: false,
            },
            Candidate {
                handle: 2,
                link: wifi,
                unmetered: true,
            },
        ];
        assert_eq!(choose(mobile, &networks), Some(1));
        for vpn in [wifi, both, Transports::default()] {
            assert_eq!(choose(vpn, &networks), Some(2));
            assert_eq!(choose(vpn, &networks[..1]), None);
        }
    }

    #[test]
    fn reject_unbound_and_ambiguous_networks() {
        let link = Transports {
            ethernet: true,
            ..Default::default()
        };
        let network = |handle, unmetered| Candidate {
            handle,
            link,
            unmetered,
        };
        assert_eq!(choose(link, &[network(0, true)]), None);
        assert_eq!(choose(link, &[network(1, true), network(2, true)]), None);
        assert_eq!(
            choose(link, &[network(1, false), network(2, true)]),
            Some(2)
        );
        assert_eq!(choose(Transports::default(), &[network(1, false)]), None);
    }
}
