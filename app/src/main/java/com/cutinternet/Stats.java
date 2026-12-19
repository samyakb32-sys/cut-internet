package com.cutinternet;

import android.util.SparseIntArray;

/** Blocked connection attempts per app (by Linux user id), since blocking started. */
final class Stats {
    private static final SparseIntArray counts = new SparseIntArray();

    private Stats() { }

    static synchronized void add(int uid) {
        counts.put(uid, counts.get(uid) + 1);
    }

    static synchronized int get(int uid) {
        return counts.get(uid);
    }

    static synchronized void clear() {
        counts.clear();
    }
}
