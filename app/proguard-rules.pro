# The Rust engine calls these by name over JNI.
-keep class com.cutinternet.Native {
    native <methods>;
    static long classify(int, byte[], int, byte[], int);
    static void onAd(int);
    static java.lang.String dnsServers();
}
