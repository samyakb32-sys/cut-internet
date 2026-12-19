package com.cutinternet;

/**
 * Test stand-in for the app's Native class, with the same callbacks, so the
 * Rust engine's calls into Java can be tested on a desktop JVM.
 * Port 81 is "cut"; everything else "ads only". Counts are printed.
 */
final class Native {
    static long classify(int proto, byte[] src, int srcPort, byte[] dst, int dstPort) {
        int uid = 1000;
        int verdict = dstPort == 81 ? 0 : 1;
        System.err.println("java classify proto=" + proto + " " + srcPort + "->" + dstPort
                + " ipLen=" + src.length + " verdict=" + verdict);
        return ((long) uid << 8) | verdict;
    }

    static void onAd(int uid) {
        System.err.println("AD BLOCKED for uid " + uid + " (java)");
    }

    static String dnsServers() {
        return System.getenv().getOrDefault("TEST_DNS", "");
    }
}
