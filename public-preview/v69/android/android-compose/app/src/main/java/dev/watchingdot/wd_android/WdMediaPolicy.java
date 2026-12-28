package dev.watchingdot.wd_android;

import java.net.URI;
import java.util.Locale;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** Media authorization boundary: permits only the paired origin and the formal WD playback routes. */
public final class WdMediaPolicy {
    private WdMediaPolicy() {}
    static final long ARCHIVE_CHUNK = 2L * 1024 * 1024;
    static final long HLS_PLAYLIST_LIMIT = 384L * 1024;
    static final long HLS_SEGMENT_LIMIT = 8L * 1024 * 1024;
    public static final String DESKTOP = "/api/services/obs-desktop/live/";
    public static final String CAMERA = "/api/services/obs-camera/native/live/";
    public static final String ARCHIVE = "/api/services/obs-camera/native/archive/";
    private static final Pattern ID = Pattern.compile("[0-9a-f]{64}");
    private static final Pattern DESKTOP_SESSION = Pattern.compile("session=[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}");
    private static final Pattern DESKTOP_FILE = Pattern.compile("(?:audio|video)[0-9]{1,2}_stream\\.m3u8|[0-9a-f]{12}_(?:audio|video)[0-9]{1,2}_(?:init|seg[0-9]{1,10})\\.mp4");
    private static final Pattern CAMERA_FILE = Pattern.compile("[A-Za-z0-9_-]{1,110}\\.(?:m3u8|mp4|m4s)");
    private static final Pattern CAMERA_SESSION = Pattern.compile("session=[A-Za-z0-9_-]{10,100}");
    private static final Pattern CONTENT_RANGE = Pattern.compile("bytes ([0-9]+)-([0-9]+)/([0-9]+)");
    private static int port(URI x) { return x.getPort() < 0 ? 443 : x.getPort(); }
    private static boolean cleanOrigin(URI u) {
        return u != null && "https".equals(u.getScheme()) && u.getHost() != null &&
                u.getRawUserInfo() == null && u.getRawFragment() == null &&
                u.getPort() != 0 && u.getPort() <= 65535;
    }
    public static URI authorize(URI paired, URI requested) {
        if (!cleanOrigin(paired) || paired.getRawQuery()!=null ||
            !(paired.getRawPath().isEmpty() || "/".equals(paired.getRawPath())) ||
            !cleanOrigin(requested) || !paired.getHost().equalsIgnoreCase(requested.getHost()) ||
            port(paired) != port(requested)) throw new IllegalArgumentException("Media origin rejected");
        String path = requested.getRawPath(), q = requested.getRawQuery();
        if (path==null || path.indexOf('%')>=0 || path.indexOf('\\')>=0) throw new IllegalArgumentException("Media path rejected");
        boolean allowed = false;
        if (path.startsWith(DESKTOP)) {
            String file = path.substring(DESKTOP.length());
            allowed = ("index.m3u8".equals(file) && q==null) ||
                       (q!=null && DESKTOP_SESSION.matcher(q).matches() && DESKTOP_FILE.matcher(file).matches());
        } else if(path.startsWith(CAMERA)) {
            String file=path.substring(CAMERA.length());
            allowed=CAMERA_FILE.matcher(file).matches() && (q==null || (!"index.m3u8".equals(file) && CAMERA_SESSION.matcher(q).matches()));
        } else if (path.startsWith(ARCHIVE)) {
            allowed=q==null && ID.matcher(path.substring(ARCHIVE.length())).matches();
        }
        if(!allowed) throw new IllegalArgumentException("Media route rejected");
        return requested;
    }
    public static boolean archive(URI authorized) { return authorized.getRawPath().startsWith(ARCHIVE); }
    public static long hlsLimit(URI authorized) {
        if (archive(authorized)) throw new IllegalArgumentException("Use bounded archive ranges");
        return authorized.getRawPath().endsWith(".m3u8") ? HLS_PLAYLIST_LIMIT : HLS_SEGMENT_LIMIT;
    }
    public static String range(long position,long requestedLength) {
        if(position<0 || requestedLength==0 || requestedLength < -1) throw new IllegalArgumentException("Invalid range");
        long count=requestedLength<0 ? ARCHIVE_CHUNK : Math.min(requestedLength,ARCHIVE_CHUNK);
        if(position > Long.MAX_VALUE-(count-1)) throw new IllegalArgumentException("Invalid range");
        return "bytes="+position+"-"+(position+count-1);
    }
    public static long verifyRange(int status,String value,long declared,long start,long requestedLength,long expectedTotal) {
        if(status!=206 || value==null || start<0 || declared<=0 || expectedTotal<=0) throw new IllegalArgumentException("Invalid range response");
        Matcher m=CONTENT_RANGE.matcher(value);
        if(!m.matches()) throw new IllegalArgumentException("Missing Content-Range");
        long first=Long.parseLong(m.group(1)), last=Long.parseLong(m.group(2)), total=Long.parseLong(m.group(3));
        long cap=requestedLength<0 ? ARCHIVE_CHUNK : Math.min(requestedLength,ARCHIVE_CHUNK);
        if(first!=start || total!=expectedTotal || last<first || last>=total || cap<=0 || last-first>=cap || last-first+1!=declared ||
                declared!=Math.min(cap,total-first)) throw new IllegalArgumentException("Unexpected archive range");
        return declared;
    }
}
