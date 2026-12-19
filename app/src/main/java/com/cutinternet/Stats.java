package com.cutinternet;

import android.util.SparseIntArray;

/** Counts per app (by Linux user id) since blocking started. */
final class Stats {
    private static final SparseIntArray tries = new SparseIntArray();
    private static final SparseIntArray ads = new SparseIntArray();
    private static int adsTotal;
    /** Goes up on every change, so the screen redraws only when needed. */
    private static int version;

    private Stats() { }

    /** A cut app tried to go online. */
    static synchronized void addTry(int uid) {
        tries.put(uid, tries.get(uid) + 1);
        version++;
    }

    /** An app tried to load an ad (uid -1: couldn't tell which app). */
    static synchronized void addAd(int uid) {
        ads.put(uid, ads.get(uid) + 1);
        adsTotal++;
        version++;
    }

    static synchronized int tries(int uid) { return tries.get(uid); }

    static synchronized int ads(int uid) { return ads.get(uid); }

    static synchronized int adsTotal() { return adsTotal; }

    static synchronized int version() { return version; }

    static synchronized void clear() {
        tries.clear();
        ads.clear();
        adsTotal = 0;
        version++;
    }
}
