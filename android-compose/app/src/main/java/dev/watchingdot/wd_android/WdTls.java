package dev.watchingdot.wd_android;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.cert.CertificateException;
import java.security.cert.X509Certificate;
import javax.net.ssl.SSLContext;
import javax.net.ssl.SSLSocketFactory;
import javax.net.ssl.TrustManager;
import javax.net.ssl.X509TrustManager;

public final class WdTls {
    private WdTls() {}
    static X509TrustManager permissionedLeaf(String sha) {
        if (sha.length() != 64 || !sha.matches("[0-9a-f]{64}"))
            throw new IllegalArgumentException("Invalid SHA-256 certificate fingerprint");
        byte[] expected = new byte[32];
        for (int i = 0; i < expected.length; ++i)
            expected[i] = (byte)Integer.parseInt(sha.substring(2*i,2*i+2),16);
        return new X509TrustManager() {
            public X509Certificate[] getAcceptedIssuers() { return new X509Certificate[0]; }
            public void checkClientTrusted(X509Certificate[] chain,String auth)
                throws CertificateException { throw new CertificateException("Unsupported client trust"); }
            public void checkServerTrusted(X509Certificate[] chain,String auth)
                throws CertificateException {
                if (chain == null || chain.length == 0 || chain[0] == null)
                    throw new CertificateException("Missing leaf");
                X509Certificate leaf = chain[0];
                leaf.checkValidity();
                final byte[] actual;
                try { actual = MessageDigest.getInstance("SHA-256").digest(leaf.getEncoded()); }
                catch (GeneralSecurityException e) { throw new CertificateException("Invalid leaf",e); }
                if (!MessageDigest.isEqual(expected,actual))
                    throw new CertificateException("Certificate fingerprint mismatch");
            }
        };
    }
    public static SSLSocketFactory socketFactory(String sha) throws GeneralSecurityException {
        SSLContext ctx = SSLContext.getInstance("TLS");
        ctx.init(null,new TrustManager[]{permissionedLeaf(sha)},null);
        return ctx.getSocketFactory();
    }
}
