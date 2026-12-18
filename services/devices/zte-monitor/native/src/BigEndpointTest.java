package wd.monitor;
public final class BigEndpointTest {
    static boolean allowed(String s) { return BigEndpoint.allowed(s, PrivateHosts.parse("172.20.24.40, 8.8.8.8, *")); }
    static void check(boolean b){if(!b)throw new AssertionError();}
    public static void main(String[] args) {
        check(allowed(""));
        check(!allowed("rtmps://8.8.8.8:31937/zte-test/synthetic-example-token"));
        check(!BigEndpoint.allowed("rtmps://172.20.24.40:31937/zte-test/synthetic-example-token"));
        check(allowed("rtmp://172.20.24.40:31937/zte-test/synthetic-example-token"));
        check(allowed("rtmps://172.20.24.40:31937/zte-test/synthetic-test-credential"));
        check(!allowed("rtmp://172.20.24.40:19363/zte-test/synthetic-example-token"));
        check(!allowed("rtmp://172.20.24.40:31937/camera/current"));
        check(!allowed("rtmp://172.20.24.40:31937/zte-test/../../service"));
        check(!allowed("rtmp://172.20.24.40:31937/zte-test/%2F12345678901234567890"));
        check(!allowed("rtmp://172.20.24.40@example.com:31937/zte-test/synthetic-example-token"));
        check(!allowed("rtmp://172.20.24.40:31937/zte-test/synthetic-example-token?x=a"));
        check(!allowed("rtmp://172.20.24.41:31937/zte-test/synthetic-example-token"));
        System.out.println("Candidate endpoint: only pinned Big private IPs, isolated path and non-production port.");
    }
}