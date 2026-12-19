package com.cutinternet;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/**
 * Alarms are wiped when the phone restarts, so set them again; and resume a
 * timer or schedule block that should still be running.
 */
public class BootReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context c, Intent intent) {
        String a = intent.getAction();
        if (!Intent.ACTION_BOOT_COMPLETED.equals(a)
                && !Intent.ACTION_MY_PACKAGE_REPLACED.equals(a)) return;

        String mode = Prefs.mode(c);
        if (Prefs.MODE_TIMER.equals(mode) && Prefs.timerEnd(c) > System.currentTimeMillis()) {
            Blocker.start(c, Prefs.MODE_TIMER);
        } else if (Prefs.MODE_MANUAL.equals(mode) && Intent.ACTION_MY_PACKAGE_REPLACED.equals(a)) {
            Blocker.start(c, Prefs.MODE_MANUAL); // keep blocking across an app update
        } else if (Scheduler.inScheduleWindow(c)) {
            Blocker.start(c, Prefs.MODE_SCHEDULE);
        } else {
            Prefs.setMode(c, ""); // a manual block does not survive a restart
        }
        Scheduler.update(c);
    }
}
