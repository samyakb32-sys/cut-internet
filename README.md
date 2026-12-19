# Cut Internet

A tiny Android app that cuts the internet for the apps you choose. No root needed.

## ⬇️ [Download CutInternet.apk](https://github.com/samyakb32-sys/cut-internet/raw/claude/quirky-galileo-uzl0sa/CutInternet.apk)

## Install

1. Open the download link above on your phone.
2. Open it and allow "Install unknown apps" when Android asks.

## Use

1. Open **Cut Internet** and tap an app (use the search box) to choose:
   - **Cut internet**: the app gets no internet at all (tag **CUT**).
   - **Block ads only** (Android 10+): the app works normally, but its ads can't load (tag **NO ADS**).
   - **Normal internet**: leave it alone.
2. Press **START BLOCKING** and accept the VPN request (first time only).
3. Changing an app while it's on takes effect right away.
4. Press **STOP BLOCKING** to give everything its internet back.

More:
- **Timer**: block the ticked apps for 15 minutes to 8 hours; internet comes back by itself.
- **Schedule**: block every day between two times (e.g. 22:00 to 07:00). Keeps working after a restart.
- **Notification**: while blocking is on, a notification shows it, with a **Stop** button.
- **Tries blocked**: each cut app shows how many times it tried to go online (Android 10+, counted since blocking started).
- **Ads stopped**: each "Block ads only" app shows how many times it tried to load an ad.
- **PIN**: when set, the PIN is needed to open the app and to stop blocking from the notification.
  It can't stop someone from turning the VPN off in Android Settings or uninstalling the app.

## Ad blocking: what to expect

- It blocks the servers of the ad networks that apps build in (Google AdMob, AppLovin,
  Unity Ads, ironSource, Meta, Pangle, Vungle, InMobi and more, see `rust/src/ads.rs`).
  This is what video players, games and most free apps use.
- It can't block ads that come from the same servers as the app's content, e.g.
  YouTube or Instagram ads.
- Some apps show "ad failed to load" and still won't let you continue. Then use
  **Cut internet** for that app instead, if it doesn't need the internet.
- Apps that use their own DNS server (rare) skip the filter when no app is set to Cut.
- Name lookups ("DNS") of these apps are sent to your network's DNS servers (or to
  Google/Cloudflare DNS if the network doesn't give any). If Private DNS is set to a
  provider in Android settings, ad blocking may not work.
- An app's ad count goes up each time it asks for an ad server's address. Android
  remembers answers for a short time, so it's a rough count.

## How it works

It uses Android's VPN feature, but nothing is sent anywhere: only the ticked apps
are routed into a local "VPN". All other apps use your normal Wi-Fi or mobile data
as usual.

The traffic of the chosen apps is handled by a small Rust engine (`rust/`) that
sleeps until one of them sends something:
- **Cut** apps: every connection is refused instantly (web connections get
  "refused", website lookups get "no such site"), so the app gives up right away.
- **Block ads only** apps: lookups of ad servers get "no such site".
  - If no app is set to **Cut**, only these apps' lookups ("DNS") go through the
    engine; the rest of their traffic goes straight to the internet, so it costs
    next to nothing.
  - If some app is set to **Cut**, Android sends all traffic of the chosen apps into
    the VPN, so the engine passes the ad-blocked apps' traffic on to the internet
    (by [ipstack](https://crates.io/crates/ipstack), a small TCP/IP stack). It uses
    9000-byte packets inside the phone, which halves its CPU use per megabyte.

Notes:
- Android allows only one VPN at a time, so it can't run alongside another VPN app.
- To keep it on after a reboot: Settings → Network → VPN → ⚙ next to Cut Internet → **Always-on VPN**.
  (Don't turn on "Block connections without VPN", that would cut every app.)

## Build

Needs the Android SDK + NDK and Rust with the Android targets:

```
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
./gradlew assembleRelease
```

Rust tests: `cd rust && cargo test`

End-to-end test of the engine on Linux (root; a tun device stands in for the
VPN): `rust/tests/linux-tunnel-test.sh`, or `VIA_JNI=1 rust/tests/linux-tunnel-test.sh`
to also run its calls into Java through a JVM. `RELEASE=1 BIG_MB=200` measures speed
and the engine's CPU time on a bigger download.
