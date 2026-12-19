# Cut Internet

A tiny Android app that cuts the internet for the apps you choose. No root needed.

## Install

1. Download `CutInternet.apk` from this repository onto your phone.
2. Open it and allow "Install unknown apps" when Android asks.

## Use

1. Open **Cut Internet**, tick the apps that should lose internet (use the search box).
2. Press **START BLOCKING** and accept the VPN request (first time only).
3. Ticking or unticking an app while it's on takes effect right away.
4. Press **STOP BLOCKING** to give everything its internet back.

## How it works

It uses Android's VPN feature, but nothing is sent anywhere: only the ticked apps
are routed into a local "VPN" that throws their traffic away. All other apps use
your normal Wi-Fi or mobile data as usual.

Notes:
- Android allows only one VPN at a time, so it can't run alongside another VPN app.
- To keep it on after a reboot: Settings → Network → VPN → ⚙ next to Cut Internet → **Always-on VPN**.
  (Don't turn on "Block connections without VPN", that would cut every app.)

## Build

```
./gradlew assembleDebug
```
