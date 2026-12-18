package wd.monitor;

import java.net.URI;
import java.util.Set;

/** Accept only pinned Big private destinations and the isolated candidate publish prefix. */
final class BigEndpoint {
    private static final Set<String> BIG=PrivateHosts.parse(BuildConfig.WD_MONITOR_ALLOWED_HOSTS);
    static boolean allowed(String endpoint) { return allowed(endpoint,BIG); }
    static boolean allowed(String endpoint, Set<String> configured) {
        if(endpoint==null||endpoint.isEmpty())return true;
        if(endpoint.length()>240)return false;
        try {
            URI u=new URI(endpoint);
            return Set.of("rtmp","rtmps").contains(u.getScheme()) && configured.contains(u.getHost())
                && u.getPort()>=1024 && u.getPort()<=65535 && u.getPort()!=19363
                && u.getRawUserInfo()==null && u.getRawQuery()==null && u.getRawFragment()==null
                && u.getRawPath().matches("/zte-test/[a-zA-Z0-9_-]{16,100}");
        } catch(Exception invalid){return false;}
    }
}