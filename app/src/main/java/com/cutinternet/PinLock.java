package com.cutinternet;

import android.content.Context;

import java.security.MessageDigest;
import java.security.SecureRandom;

/** Optional PIN that must be entered to open the app. Only a salted hash is stored. */
final class PinLock {
    private PinLock() { }

    static boolean isSet(Context c) {
        return Prefs.sp(c).contains("pinHash");
    }

    static boolean check(Context c, String pin) {
        String salt = Prefs.sp(c).getString("pinSalt", "");
        return hash(salt, pin).equals(Prefs.sp(c).getString("pinHash", null));
    }

    static void set(Context c, String pin) {
        byte[] s = new byte[16];
        new SecureRandom().nextBytes(s);
        String salt = hex(s);
        Prefs.sp(c).edit().putString("pinSalt", salt).putString("pinHash", hash(salt, pin)).apply();
    }

    static void remove(Context c) {
        Prefs.sp(c).edit().remove("pinSalt").remove("pinHash").apply();
    }

    private static String hash(String salt, String pin) {
        try {
            MessageDigest md = MessageDigest.getInstance("SHA-256");
            return hex(md.digest((salt + ":" + pin).getBytes("UTF-8")));
        } catch (Exception e) {
            throw new RuntimeException(e);
        }
    }

    private static String hex(byte[] b) {
        StringBuilder sb = new StringBuilder();
        for (byte x : b) sb.append(String.format("%02x", x));
        return sb.toString();
    }
}
