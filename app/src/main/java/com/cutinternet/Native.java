package com.cutinternet;

/** The packet loop, written in Rust (see rust/src/lib.rs). */
final class Native {
    static {
        System.loadLibrary("cutnet");
    }

    private Native() { }

    /**
     * Answers every packet in the tunnel with an instant refusal. Blocks until
     * the writing end of the stop pipe is closed or the tunnel goes away.
     */
    static native void run(int tunFd, int stopFd);
}
