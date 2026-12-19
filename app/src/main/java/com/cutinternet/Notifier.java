package com.cutinternet;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.os.Build;
import android.text.format.DateFormat;

/** The "internet is cut" notification shown while blocking is on. */
final class Notifier {
    private static final String CHANNEL = "blocking";
    private static final int ID = 1;

    private Notifier() { }

    static void show(Context c, int cut, int ads) {
        NotificationManager nm = c.getSystemService(NotificationManager.class);
        if (Build.VERSION.SDK_INT >= 26) {
            nm.createNotificationChannel(new NotificationChannel(
                    CHANNEL, "Blocking on", NotificationManager.IMPORTANCE_LOW));
        }

        String text = summary(cut, ads);
        String until = until(c);
        if (until != null) text += " · until " + until;

        // "Stop" opens the app, so a PIN (if set) is asked first.
        PendingIntent open = PendingIntent.getActivity(c, 0,
                new Intent(c, MainActivity.class), PendingIntent.FLAG_IMMUTABLE);
        PendingIntent stop = PendingIntent.getActivity(c, 1,
                new Intent(c, MainActivity.class).putExtra(MainActivity.EXTRA_STOP, true),
                PendingIntent.FLAG_IMMUTABLE);

        Notification.Builder b = Build.VERSION.SDK_INT >= 26
                ? new Notification.Builder(c, CHANNEL)
                : new Notification.Builder(c).setPriority(Notification.PRIORITY_LOW);
        b.setSmallIcon(R.drawable.ic_stat)
                .setContentTitle("Cut Internet is on")
                .setContentText(text)
                .setContentIntent(open)
                .setOngoing(true)
                .setShowWhen(false)
                .addAction(new Notification.Action.Builder(null, "Stop", stop).build());
        try {
            nm.notify(ID, b.build());
        } catch (SecurityException ignored) { // notifications not allowed
        }
    }

    /** "Internet cut for 2 apps, ads blocked in 1 app". */
    static String summary(int cut, int ads) {
        StringBuilder sb = new StringBuilder();
        if (cut > 0) sb.append("Internet cut for ").append(apps(cut));
        if (ads > 0) {
            sb.append(sb.length() > 0 ? ", ads" : "Ads").append(" blocked in ").append(apps(ads));
        }
        return sb.toString();
    }

    private static String apps(int n) {
        return n + (n == 1 ? " app" : " apps");
    }

    static void cancel(Context c) {
        c.getSystemService(NotificationManager.class).cancel(ID);
    }

    /** "21:30" if blocking will stop by itself, else null. */
    static String until(Context c) {
        String mode = Prefs.mode(c);
        long t;
        if (Prefs.MODE_TIMER.equals(mode)) {
            t = Prefs.timerEnd(c);
        } else if (Prefs.MODE_SCHEDULE.equals(mode)) {
            t = Scheduler.next(Prefs.scheduleEnd(c));
        } else {
            return null;
        }
        return DateFormat.getTimeFormat(c).format(t);
    }
}
