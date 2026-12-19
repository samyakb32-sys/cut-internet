package com.cutinternet;

import android.content.Context;
import android.content.SharedPreferences;

import java.util.HashSet;
import java.util.Set;

final class Prefs {
    private static SharedPreferences sp(Context c) {
        return c.getSharedPreferences("cut", Context.MODE_PRIVATE);
    }

    static Set<String> blocked(Context c) {
        return new HashSet<>(sp(c).getStringSet("blocked", new HashSet<>()));
    }

    static void setBlocked(Context c, Set<String> pkgs) {
        sp(c).edit().putStringSet("blocked", new HashSet<>(pkgs)).apply();
    }
}
