package dev.watchingdot.wd_android;
import java.net.URI;
import java.util.Locale;

/** Public distribution: an explicit owner-confirmed private HTTPS origin and leaf hash. No implicit trust. */
public final class PublicEnrollmentPolicy {
    private PublicEnrollmentPolicy() {}
    public static URI origin(String value) {
        URI u=URI.create(value.trim());
        String h=u.getHost();
        if (!"https".equals(u.getScheme()) || h==null || u.getRawUserInfo()!=null ||
            u.getRawQuery()!=null || u.getRawFragment()!=null ||
            !(u.getRawPath()==null || u.getRawPath().isEmpty() || "/".equals(u.getRawPath())) ||
            u.getPort()==0 || u.getPort() < -1 || u.getPort()>65535) throw new IllegalArgumentException("Private HTTPS origin required");
        String[] parts=h.split("\\.",-1);
        if(parts.length!=4) throw new IllegalArgumentException("Private IPv4 required");
        int[] b=new int[4];
        for(int i=0;i<4;i++) {
            if(!parts[i].matches("0|[1-9][0-9]{0,2}")) throw new IllegalArgumentException("Invalid IPv4");
            b[i]=Integer.parseInt(parts[i]);
            if(b[i]>255) throw new IllegalArgumentException("Invalid IPv4");
        }
        if(!(b[0]==10 || (b[0]==192 && b[1]==168) ||
             (b[0]==172 && b[1]>=16 && b[1]<=31) ||
             (b[0]==100 && b[1]>=64 && b[1]<=127))) throw new IllegalArgumentException("Private IPv4 required");
        return URI.create("https://"+h+(u.getPort()==-1 || u.getPort()==443?"":":"+u.getPort()));
    }
    public static String fingerprint(String entered) {
        String p=entered.trim().replace(":","").toLowerCase(Locale.ROOT);
        if(!p.matches("[0-9a-f]{64}")) throw new IllegalArgumentException("Explicit SHA-256 fingerprint required");
        return p;
    }
    public static boolean sameOrigin(URI enrolled, URI requested) {
        try {
            if(requested.getRawUserInfo()!=null || requested.getHost()==null ||
               !"https".equals(requested.getScheme())) return false;
            int port=requested.getPort()==-1?443:requested.getPort();
            int expected=enrolled.getPort()==-1?443:enrolled.getPort();
            return enrolled.getHost().equals(requested.getHost()) && port==expected;
        } catch(RuntimeException e) {return false;}
    }
}
