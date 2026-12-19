package com.cutinternet;

/** The packet loop, written in Rust (see rust/src/lib.rs). */
final class Native {
    static {
        System.loadLibrary("cutnet");
    }

    /** Bytes of attempt info before the refusal packet in {@link #next}'s output. */
    static final int HDR = 38;

    private Native() { }

    /**
     * Refuses packets in the tunnel until a new connection attempt arrives, then
     * fills {@code out} with [attempt info (HDR bytes)][refusal packet] and returns
     * the bytes used. The caller writes the refusal to the tunnel. Returns -1 once
     * the writing end of the stop pipe is closed or the tunnel goes away.
     */
    static native int next(int tunFd, int stopFd, byte[] out);
}
