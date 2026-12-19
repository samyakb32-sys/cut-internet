package com.cutinternet;

import android.app.AlarmManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.os.Build;

import java.util.Calendar;

/** Alarms for the timer's end and for the daily schedule. */
final class Scheduler {
    static final String TIMER_END = "com.cutinternet.TIMER_END";
    static final String SCHED_START = "com.cutinternet.SCHED_START";
    static final String SCHED_END = "com.cutinternet.SCHED_END";

    private Scheduler() { }

    /** Sets or clears every alarm to match the saved settings. */
    static void update(Context c) {
        long timerEnd = Prefs.timerEnd(c);
        if (Prefs.MODE_TIMER.equals(Prefs.mode(c)) && timerEnd > System.currentTimeMillis()) {
            set(c, TIMER_END, timerEnd);
        } else {
            cancel(c, TIMER_END);
        }
        if (Prefs.scheduleOn(c)) {
            set(c, SCHED_START, next(Prefs.scheduleStart(c)));
            set(c, SCHED_END, next(Prefs.scheduleEnd(c)));
        } else {
            cancel(c, SCHED_START);
            cancel(c, SCHED_END);
        }
    }

    /** True if the schedule is on and now is inside its window. */
    static boolean inScheduleWindow(Context c) {
        if (!Prefs.scheduleOn(c)) return false;
        Calendar now = Calendar.getInstance();
        int m = now.get(Calendar.HOUR_OF_DAY) * 60 + now.get(Calendar.MINUTE);
        int s = Prefs.scheduleStart(c), e = Prefs.scheduleEnd(c);
        return s <= e ? (m >= s && m < e) : (m >= s || m < e); // second case crosses midnight
    }

    /** The next time today or tomorrow at {@code minutes} after midnight. */
    static long next(int minutes) {
        Calendar c = Calendar.getInstance();
        c.set(Calendar.HOUR_OF_DAY, minutes / 60);
        c.set(Calendar.MINUTE, minutes % 60);
        c.set(Calendar.SECOND, 0);
        c.set(Calendar.MILLISECOND, 0);
        if (c.getTimeInMillis() <= System.currentTimeMillis()) c.add(Calendar.DAY_OF_MONTH, 1);
        return c.getTimeInMillis();
    }

    private static PendingIntent intent(Context c, String action) {
        return PendingIntent.getBroadcast(c, action.hashCode(),
                new Intent(c, AlarmReceiver.class).setAction(action),
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    private static void set(Context c, String action, long at) {
        AlarmManager am = c.getSystemService(AlarmManager.class);
        PendingIntent pi = intent(c, action);
        if (Build.VERSION.SDK_INT >= 31 && !am.canScheduleExactAlarms()) {
            am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi); // may be a few minutes late
        } else {
            am.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi);
        }
    }

    private static void cancel(Context c, String action) {
        c.getSystemService(AlarmManager.class).cancel(intent(c, action));
    }
}
