package com.cutinternet;

import android.content.Context;
import android.content.Intent;
import android.net.VpnService;

/** Starts and stops blocking; used by the screen, the timer and the schedule. */
final class Blocker {
    private Blocker() { }

    /** False if the VPN permission is missing or no app is ticked. */
    static boolean start(Context c, String mode) {
        if (VpnService.prepare(c) != null || Prefs.blocked(c).isEmpty()) return false;
        if (!BlockVpnService.running) Stats.clear();
        Prefs.setMode(c, mode);
        if (!Prefs.MODE_TIMER.equals(mode)) Prefs.setTimerEnd(c, 0);
        try {
            c.startService(new Intent(c, BlockVpnService.class));
        } catch (IllegalStateException e) { // not allowed from the background right now
            Prefs.setMode(c, "");
            return false;
        }
        BlockVpnService.running = true;
        Scheduler.update(c);
        return true;
    }

    static void stop(Context c) {
        Prefs.setMode(c, "");
        Prefs.setTimerEnd(c, 0);
        Scheduler.update(c);
        Notifier.cancel(c);
        if (BlockVpnService.running) {
            try {
                c.startService(new Intent(c, BlockVpnService.class)
                        .setAction(BlockVpnService.ACTION_STOP));
            } catch (IllegalStateException ignored) { }
            BlockVpnService.running = false;
        }
    }

    /** Re-applies the list of ticked apps if blocking is on. */
    static void refreshApps(Context c) {
        if (!BlockVpnService.running) return;
        if (Prefs.blocked(c).isEmpty()) {
            stop(c);
        } else {
            c.startService(new Intent(c, BlockVpnService.class));
        }
    }
}
