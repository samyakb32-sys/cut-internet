package com.cutinternet;

import android.net.ConnectivityManager;
import android.net.LinkProperties;
import android.os.Build;

import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.util.Collections;
import java.util.Set;

/**
 * The packet engine, written in Rust (see rust/src/engine.rs), and the
 * callbacks it uses to ask which app a connection belongs to.
 */
final class Native {
    static {
        System.loadLibrary("cutnet");
    }

    /** Verdicts for {@link #classify}; must match rust/src/lib.rs. */
    private static final int REFUSE = 0, FORWARD = 1, UNKNOWN = 2;

    static volatile ConnectivityManager cm;
    /** Apps whose internet is cut, and apps that only have ads blocked (by uid). */
    static volatile Set<Integer> cutUids = Collections.emptySet();
    static volatile Set<Integer> adUids = Collections.emptySet();
    /** The phone's real DNS servers, comma-separated. */
    private static volatile String dns = "";

    private Native() { }

    /**
     * Runs the engine on the VPN tunnel. Blocks until the writing end of the
     * stop pipe is closed or the tunnel goes away.
     */
    static native void run(int tunFd, int stopFd);

    static void setDns(LinkProperties lp) {
        StringBuilder sb = new StringBuilder();
        if (lp != null) {
            for (InetAddress a : lp.getDnsServers()) {
                if (sb.length() > 0) sb.append(',');
                sb.append(a.getHostAddress());
            }
        }
        dns = sb.toString();
    }

    // ---- called from Rust, on the engine thread ----

    /** Returns (uid << 8) | verdict for a new connection. */
    @SuppressWarnings("unused")
    static long classify(int proto, byte[] src, int srcPort, byte[] dst, int dstPort) {
        int uid = -1;
        if (Build.VERSION.SDK_INT >= 29 && cm != null) {
            try {
                uid = cm.getConnectionOwnerUid(proto,
                        new InetSocketAddress(InetAddress.getByAddress(src), srcPort),
                        new InetSocketAddress(InetAddress.getByAddress(dst), dstPort));
            } catch (Exception ignored) {
                uid = -1;
            }
        }
        int verdict;
        if (uid >= 0 && adUids.contains(uid)) {
            verdict = FORWARD;
        } else if (uid >= 0 && cutUids.contains(uid)) {
            verdict = REFUSE;
            Stats.addTry(uid);
        } else if (uid < 0 && !adUids.isEmpty()) {
            verdict = UNKNOWN; // DNS still gets ad filtering; anything else is refused
        } else {
            verdict = REFUSE;
        }
        return ((long) uid << 8) | verdict;
    }

    /** An app tried to reach an ad server; uid is -1 if the app is unknown. */
    @SuppressWarnings("unused")
    static void onAd(int uid) {
        Stats.addAd(uid);
    }

    @SuppressWarnings("unused")
    static String dnsServers() {
        return dns;
    }
}
