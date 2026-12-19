package com.cutinternet;

import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.ConnectivityManager;
import android.net.LinkProperties;
import android.net.Network;
import android.net.VpnService;
import android.os.ParcelFileDescriptor;

import java.io.IOException;
import java.util.HashSet;
import java.util.Set;

/**
 * A local "VPN" that captures only the traffic of the chosen apps; every other
 * app keeps its normal connection. The Rust engine ({@link Native}) then:
 *  - refuses every connection of apps whose internet is cut, at once;
 *  - for apps that only have ads blocked, answers questions for ad servers with
 *    "no such domain" and passes everything else on to the real internet.
 */
public class BlockVpnService extends VpnService {
    static final String ACTION_STOP = "com.cutinternet.STOP";
    static volatile boolean running;

    /** Closing this tells the current engine to finish. */
    private ParcelFileDescriptor stopSignal;
    private ConnectivityManager.NetworkCallback dnsWatcher;

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && ACTION_STOP.equals(intent.getAction())) {
            shutdown();
            return START_NOT_STICKY;
        }

        Builder b = new Builder()
                .setSession("Cut Internet")
                .setMtu(Native.MTU)
                .addAddress("10.111.222.1", 32)
                .addAddress("fd00:1:2:3::1", 128)
                .addDnsServer("10.111.222.2");

        PackageManager pm = getPackageManager();
        Set<Integer> cutUids = new HashSet<>(), adUids = new HashSet<>();
        Set<String> ads = Prefs.adBlockSupported() ? Prefs.ads(this) : new HashSet<>();
        for (String pkg : Prefs.blocked(this)) add(b, pm, pkg, cutUids);
        for (String pkg : ads) add(b, pm, pkg, adUids);

        if (cutUids.isEmpty()) {
            // Only ad blocking: send just the apps' DNS questions through the
            // tunnel. Everything else goes straight to the internet, so the
            // engine has almost nothing to do.
            b.addRoute("10.111.222.2", 32);
        } else {
            // Cut apps need all their traffic in the tunnel (and then so do the
            // ad-blocked apps, whose other traffic the engine passes on).
            b.addRoute("0.0.0.0", 0);
            b.addRoute("::", 0);
        }

        // With no app added, a VPN would capture *every* app, so don't start one.
        if (cutUids.isEmpty() && adUids.isEmpty()) {
            shutdown();
            return START_NOT_STICKY;
        }

        ParcelFileDescriptor tun = b.establish();
        if (tun == null) { // VPN permission not granted
            shutdown();
            return START_NOT_STICKY;
        }

        ParcelFileDescriptor[] pipe;
        try {
            pipe = ParcelFileDescriptor.createPipe();
        } catch (IOException e) {
            close(tun);
            shutdown();
            return START_NOT_STICKY;
        }
        Native.cutUids = cutUids;
        Native.adUids = adUids;
        watchDns();

        stopWorker();
        stopSignal = pipe[1];
        ParcelFileDescriptor stopRead = pipe[0];
        boolean anyCut = !cutUids.isEmpty();
        new Thread(() -> {
            try {
                Native.run(tun.getFd(), stopRead.getFd(), Native.MTU, anyCut);
            } finally {
                close(tun);
                close(stopRead);
            }
        }, "cut-internet").start();

        if (Prefs.mode(this).isEmpty()) Prefs.setMode(this, Prefs.MODE_MANUAL); // e.g. Always-on VPN
        running = true;
        Notifier.show(this, cutUids.size(), adUids.size());
        return START_STICKY;
    }

    private void add(Builder b, PackageManager pm, String pkg, Set<Integer> uids) {
        if (pkg.equals(getPackageName())) return;
        try {
            int uid = pm.getApplicationInfo(pkg, 0).uid;
            b.addAllowedApplication(pkg);
            uids.add(uid);
        } catch (PackageManager.NameNotFoundException ignored) {
            // app was uninstalled
        }
    }

    /**
     * Keeps the engine told about the phone's real DNS servers. This app is not
     * inside its own VPN, so its default network is the real Wi-Fi or mobile one.
     */
    private void watchDns() {
        ConnectivityManager cm = getSystemService(ConnectivityManager.class);
        Native.cm = cm;
        if (dnsWatcher != null) return;
        try {
            Network n = cm.getActiveNetwork();
            if (n != null) Native.setDns(cm.getLinkProperties(n));
            dnsWatcher = new ConnectivityManager.NetworkCallback() {
                @Override
                public void onLinkPropertiesChanged(Network network, LinkProperties lp) {
                    Native.setDns(lp);
                }
            };
            cm.registerDefaultNetworkCallback(dnsWatcher);
        } catch (RuntimeException e) {
            dnsWatcher = null;
        }
    }

    private void stopWatchingDns() {
        if (dnsWatcher == null) return;
        try {
            getSystemService(ConnectivityManager.class).unregisterNetworkCallback(dnsWatcher);
        } catch (RuntimeException ignored) { }
        dnsWatcher = null;
    }

    private void stopWorker() {
        close(stopSignal);
        stopSignal = null;
    }

    private void shutdown() {
        stopWorker();
        stopWatchingDns();
        running = false;
        Notifier.cancel(this);
        stopSelf();
    }

    private static void close(ParcelFileDescriptor fd) {
        if (fd != null) {
            try { fd.close(); } catch (IOException ignored) { }
        }
    }

    @Override
    public void onRevoke() { // another VPN took over, or the user turned it off in Settings
        Prefs.setMode(this, "");
        shutdown();
    }

    @Override
    public void onDestroy() {
        stopWorker();
        stopWatchingDns();
        running = false;
        Notifier.cancel(this);
        super.onDestroy();
    }
}
