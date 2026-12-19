package com.cutinternet;

import android.content.Context;
import android.content.SharedPreferences;

import java.util.HashSet;
import java.util.Set;

final class Prefs {
    /** Why blocking is on: who may switch it off automatically. */
    static final String MODE_MANUAL = "manual", MODE_TIMER = "timer", MODE_SCHEDULE = "schedule";

    private Prefs() { }

    static SharedPreferences sp(Context c) {
        return c.getSharedPreferences("cut", Context.MODE_PRIVATE);
    }

    static Set<String> blocked(Context c) {
        return new HashSet<>(sp(c).getStringSet("blocked", new HashSet<>()));
    }

    static void setBlocked(Context c, Set<String> pkgs) {
        sp(c).edit().putStringSet("blocked", new HashSet<>(pkgs)).apply();
    }

    /** Apps that only have their ads blocked. */
    static Set<String> ads(Context c) {
        return new HashSet<>(sp(c).getStringSet("ads", new HashSet<>()));
    }

    static void setAds(Context c, Set<String> pkgs) {
        sp(c).edit().putStringSet("ads", new HashSet<>(pkgs)).apply();
    }

    /** Ad blocking needs Android 10 to tell apps apart. */
    static boolean adBlockSupported() {
        return android.os.Build.VERSION.SDK_INT >= 29;
    }

    /** True if any app is set to be cut or (where supported) to have ads blocked. */
    static boolean anyApps(Context c) {
        return !blocked(c).isEmpty() || (adBlockSupported() && !ads(c).isEmpty());
    }

    static String mode(Context c) { return sp(c).getString("mode", ""); }

    static void setMode(Context c, String m) { sp(c).edit().putString("mode", m).apply(); }

    /** When the running timer ends (ms since epoch), or 0. */
    static long timerEnd(Context c) { return sp(c).getLong("timerEnd", 0); }

    static void setTimerEnd(Context c, long t) { sp(c).edit().putLong("timerEnd", t).apply(); }

    static boolean scheduleOn(Context c) { return sp(c).getBoolean("schedOn", false); }

    /** Minutes after midnight. */
    static int scheduleStart(Context c) { return sp(c).getInt("schedStart", 22 * 60); }

    static int scheduleEnd(Context c) { return sp(c).getInt("schedEnd", 7 * 60); }

    static void setSchedule(Context c, boolean on, int start, int end) {
        sp(c).edit().putBoolean("schedOn", on).putInt("schedStart", start)
                .putInt("schedEnd", end).apply();
    }
}
