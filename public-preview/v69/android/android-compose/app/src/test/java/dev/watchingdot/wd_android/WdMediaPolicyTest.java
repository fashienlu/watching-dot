package dev.watchingdot.wd_android;

import java.net.URI;
import org.junit.Test;
import static org.junit.Assert.*;

public class WdMediaPolicyTest {
    private static final URI ORIGIN=URI.create("https://example.test");
    private static final String SESSION="?session=01234567-1111-2222-abcd-111111111111";
    private static void reject(Runnable test) { try { test.run(); fail("expected rejection"); } catch(IllegalArgumentException expected){} }
    private static URI allowed(String route) { return WdMediaPolicy.authorize(ORIGIN, ORIGIN.resolve(route)); }
    @Test public void permitsRealBackendShapes() {
        assertEquals(384*1024L, WdMediaPolicy.hlsLimit(allowed(WdMediaPolicy.DESKTOP+"index.m3u8")));
        assertEquals(8*1024*1024L, WdMediaPolicy.hlsLimit(allowed(WdMediaPolicy.DESKTOP+"123456789abc_video1_init.mp4"+SESSION)));
        allowed(WdMediaPolicy.DESKTOP+"audio1_stream.m3u8"+SESSION);
        allowed(WdMediaPolicy.CAMERA+"123_video1_seg2.m4s"+SESSION);
        assertTrue(WdMediaPolicy.archive(allowed(WdMediaPolicy.ARCHIVE+"a".repeat(64))));
    }
    @Test public void rejectsCredentialsExfiltrationAndUnrelatedRoutes() {
        for(String path:new String[]{"http://example.test"+WdMediaPolicy.DESKTOP+"index.m3u8","https://evil.test"+WdMediaPolicy.CAMERA+"index.m3u8","https://x@example.test"+WdMediaPolicy.CAMERA+"index.m3u8","https://example.test:444"+WdMediaPolicy.CAMERA+"index.m3u8","https://example.test/api/codex-proxy/admin","https://example.test"+WdMediaPolicy.CAMERA+"index.m3u8#fragment","https://example.test"+WdMediaPolicy.CAMERA+"%2e%2e/index.m3u8"})
            reject(()->WdMediaPolicy.authorize(ORIGIN,URI.create(path)));
        for(String path:new String[]{WdMediaPolicy.DESKTOP+"video1_stream.m3u8",WdMediaPolicy.DESKTOP+"audio100_stream.m3u8"+SESSION,WdMediaPolicy.CAMERA+"index.m3u8"+SESSION,WdMediaPolicy.ARCHIVE+"A".repeat(64),WdMediaPolicy.ARCHIVE+"a".repeat(64)+"?x=1",WdMediaPolicy.DESKTOP+"video1_stream.m3u8"+SESSION+"&extra=x"})
            reject(()->allowed(path));
    }
    @Test public void boundedRangeAndVerified206() {
        assertEquals("bytes=0-2097151",WdMediaPolicy.range(0,-1));
        assertEquals("bytes=2097152-2097154",WdMediaPolicy.range(2097152,3));
        assertEquals(2L,WdMediaPolicy.verifyRange(206,"bytes 2097152-2097153/2097154",2,2097152,-1,2097154));
        reject(()->WdMediaPolicy.range(-1,1));
        reject(()->WdMediaPolicy.range(Long.MAX_VALUE,2));
        reject(()->WdMediaPolicy.verifyRange(200,"bytes 0-1/2",2,0,-1,2));
        reject(()->WdMediaPolicy.verifyRange(206,"bytes 1-2/3",2,0,-1,3));
        reject(()->WdMediaPolicy.verifyRange(206,"bytes 0-1/3",2,0,-1,3));
        reject(()->WdMediaPolicy.verifyRange(206,"bytes 0-2/3",3,0,-1,4));
    }
}
