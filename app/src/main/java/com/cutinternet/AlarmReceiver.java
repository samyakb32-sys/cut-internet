package com.cutinternet;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** Timer and schedule alarms (not exported: only our own alarms reach it). */
public class AlarmReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context c, Intent intent) {
        String a = String.valueOf(intent.getAction());
        String mode = Prefs.mode(c);
        switch (a) {
            case Scheduler.TIMER_END:
                if (Prefs.MODE_TIMER.equals(mode)) Blocker.stop(c);
                break;
            case Scheduler.SCHED_START:
                // Leave a manual or timer block alone; otherwise start.
                if (!BlockVpnService.running) Blocker.start(c, Prefs.MODE_SCHEDULE);
                break;
            case Scheduler.SCHED_END:
                if (Prefs.MODE_SCHEDULE.equals(mode)) Blocker.stop(c);
                break;
        }
        Scheduler.update(c); // set tomorrow's alarms
    }
}
