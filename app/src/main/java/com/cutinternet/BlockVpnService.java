package com.cutinternet;

import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.VpnService;
import android.os.ParcelFileDescriptor;

import java.io.IOException;
import java.util.Set;

/**
 * A local "VPN" that captures only the traffic of the blocked apps and never
 * forwards it anywhere, so those apps have no internet. Every other app is
 * left out of the VPN and keeps its normal connection. Nothing leaves the phone.
 */
public class BlockVpnService extends VpnService {
    static final String ACTION_STOP = "com.cutinternet.STOP";
    static volatile boolean running;

    private ParcelFileDescriptor tun;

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

        ParcelFileDescriptor newTun = b.establish();
        if (newTun == null) { // VPN permission not granted
            shutdown();
            return START_NOT_STICKY;
        }
        // Packets written to the tunnel are never read: they are simply dropped.
        closeTun();
        tun = newTun;
        running = true;
        return START_STICKY;
    }

    private void closeTun() {
        if (tun != null) {
            try { tun.close(); } catch (IOException ignored) { }
            tun = null;
        }
    }

    private void shutdown() {
        closeTun();
        running = false;
        stopSelf();
    }

    @Override
    public void onRevoke() { // another VPN took over, or the user turned it off
        shutdown();
    }

    @Override
    public void onDestroy() {
        closeTun();
        running = false;
        super.onDestroy();
    }
}
