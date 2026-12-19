package com.cutinternet;

import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.ConnectivityManager;
import android.net.VpnService;
import android.os.Build;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.system.ErrnoException;
import android.system.Os;

import java.io.IOException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.util.Arrays;
import java.util.Set;

/**
 * A local "VPN" that captures only the traffic of the blocked apps and never
 * forwards it anywhere, so those apps have no internet. Every other app is
 * left out of the VPN and keeps its normal connection. Nothing leaves the phone.
 * The Rust packet loop ({@link Native}) refuses each blocked connection at once,
 * so apps give up immediately instead of waiting for a timeout.
 */
public class BlockVpnService extends VpnService {
    static final String ACTION_STOP = "com.cutinternet.STOP";
    static volatile boolean running;

    /** Closing this tells the current packet loop to finish. */
    private ParcelFileDescriptor stopSignal;

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && ACTION_STOP.equals(intent.getAction())) {
            shutdown();
            return START_NOT_STICKY;
        }

        Set<String> blocked = Prefs.blocked(this);
        Builder b = new Builder()
                .setSession("Cut Internet")
                .addAddress("10.111.222.1", 32)
                .addAddress("fd00:1:2:3::1", 128)
                .addDnsServer("10.111.222.2")
                .addRoute("0.0.0.0", 0)
                .addRoute("::", 0);

        int added = 0;
        for (String pkg : blocked) {
            if (pkg.equals(getPackageName())) continue;
            try {
                b.addAllowedApplication(pkg);
                added++;
            } catch (PackageManager.NameNotFoundException ignored) {
                // app was uninstalled
            }
        }
        // With no app added, a VPN would capture *every* app, so don't start one.
        if (added == 0) {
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
        stopWorker();
        stopSignal = pipe[1];
        ParcelFileDescriptor stopRead = pipe[0];
        new Thread(() -> refuseAll(tun, stopRead), "cut-internet").start();

        if (Prefs.mode(this).isEmpty()) Prefs.setMode(this, Prefs.MODE_MANUAL); // e.g. Always-on VPN
        running = true;
        Notifier.show(this, added);
        return START_STICKY;
    }

    /** Runs the Rust loop, counting each refused connection attempt per app. */
    private void refuseAll(ParcelFileDescriptor tun, ParcelFileDescriptor stopRead) {
        ConnectivityManager cm = getSystemService(ConnectivityManager.class);
        byte[] buf = new byte[65535 + Native.HDR];
        try {
            while (true) {
                int n = Native.next(tun.getFd(), stopRead.getFd(), buf);
                if (n < 0) break;
                // Find the app while its connection still exists, then refuse it.
                if (Build.VERSION.SDK_INT >= 29) count(cm, buf);
                try {
                    Os.write(tun.getFileDescriptor(), buf, Native.HDR, n - Native.HDR);
                } catch (ErrnoException | java.io.InterruptedIOException ignored) { }
            }
        } finally {
            close(tun);
            close(stopRead);
        }
    }

    @android.annotation.TargetApi(29)
    private static void count(ConnectivityManager cm, byte[] h) {
        try {
            int len = h[1] == 6 ? 16 : 4;
            InetAddress app = InetAddress.getByAddress(Arrays.copyOfRange(h, 6, 6 + len));
            InetAddress remote = InetAddress.getByAddress(Arrays.copyOfRange(h, 22, 22 + len));
            int appPort = ((h[2] & 0xFF) << 8) | (h[3] & 0xFF);
            int remotePort = ((h[4] & 0xFF) << 8) | (h[5] & 0xFF);
            int uid = cm.getConnectionOwnerUid(h[0],
                    new InetSocketAddress(app, appPort), new InetSocketAddress(remote, remotePort));
            if (uid != Process.INVALID_UID) Stats.add(uid);
        } catch (Exception ignored) {
            // can't tell which app it was; it is still refused
        }
    }

    private void stopWorker() {
        close(stopSignal);
        stopSignal = null;
    }

    private void shutdown() {
        stopWorker();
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
        running = false;
        Notifier.cancel(this);
        super.onDestroy();
    }
}
