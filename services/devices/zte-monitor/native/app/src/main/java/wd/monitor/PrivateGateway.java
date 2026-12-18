package wd.monitor;

import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.security.*;
import java.security.cert.*;
import java.util.Set;
import javax.net.ssl.*;
import org.json.JSONObject;

final class PrivateGateway {
    static final int CHUNK = 4*1024*1024;
    private static final Set<String> BIG=PrivateHosts.parse(BuildConfig.WD_MONITOR_ALLOWED_HOSTS);
    private final URL base;
    private final String token;
    private final SSLSocketFactory sockets;
    private final String host;
    PrivateGateway(String url,String pin,String token) throws Exception {
        URI u=new URI(url);
        if(!"https".equals(u.getScheme())||!BIG.contains(u.getHost())||u.getPort()<1024||u.getPort()>65535||
            u.getRawUserInfo()!=null||u.getRawQuery()!=null||u.getRawFragment()!=null||
            !(u.getPath().isEmpty()||u.getPath().equals("/"))||
            pin==null||!pin.matches("(?i)[a-f0-9]{64}")||token==null||!token.matches("[A-Za-z0-9_-]{32,128}"))
            throw new IllegalArgumentException("invalid private Big connection");
        host=u.getHost();base=u.toURL();this.token=token;
        byte[] expected=new byte[32];for(int i=0;i<32;i++)expected[i]=(byte)Integer.parseInt(pin.substring(i*2,i*2+2),16);
        X509TrustManager t=new X509TrustManager(){
            @Override public void checkClientTrusted(X509Certificate[] ignored,String type)throws CertificateException{throw new CertificateException("client not expected");}
            @Override public void checkServerTrusted(X509Certificate[] chain,String type)throws CertificateException{
                if(chain==null||chain.length<1)throw new CertificateException("missing server cert");
                try{
                    chain[0].checkValidity();
                    if(!MessageDigest.isEqual(expected,MessageDigest.getInstance("SHA-256").digest(chain[0].getEncoded())))
                        throw new CertificateException("wrong Big certificate");
                }catch(GeneralSecurityException e){throw new CertificateException("unverified Big certificate",e);}
            }
            @Override public X509Certificate[] getAcceptedIssuers(){return new X509Certificate[0];}
        };
        SSLContext ssl=SSLContext.getInstance("TLS");ssl.init(null,new TrustManager[]{t},null);sockets=ssl.getSocketFactory();
    }
    JSONObject exchange(String method,String path,byte[] body,int length,Long offset) throws Exception {
        URL url=new URL(base,path);
        HttpsURLConnection c=(HttpsURLConnection)url.openConnection(Proxy.NO_PROXY);
        c.setSSLSocketFactory(sockets);
        // URL is already an allowlisted private literal; TrustManager requires the exact Big leaf-certificate pin.
        c.setHostnameVerifier((name,session)->host.equals(name));
        c.setRequestMethod(method);c.setConnectTimeout(5000);c.setReadTimeout(9500);
        c.setInstanceFollowRedirects(false);c.setUseCaches(false);
        c.setRequestProperty("Authorization","Bearer "+token);c.setRequestProperty("Accept","application/json");
        if(offset!=null)c.setRequestProperty("X-Segment-Offset",Long.toString(offset));
        try {
            if(body!=null || "POST".equals(method)){
                c.setDoOutput(true);c.setFixedLengthStreamingMode(length);
                c.setRequestProperty("Content-Type",offset==null?"application/json":"video/mp4");
                try(OutputStream out=c.getOutputStream()){if(length>0)out.write(body,0,length);}
            }
            int code=c.getResponseCode();
            if(code<200||code>=300)throw new IOException("Big rejected gateway call: "+code);
            try(InputStream in=c.getInputStream();ByteArrayOutputStream out=new ByteArrayOutputStream()){
                byte[] b=new byte[1024];int count;
                while((count=in.read(b))!=-1){if(out.size()+count>8192)throw new IOException("oversized gateway reply");out.write(b,0,count);}
                return new JSONObject(new String(out.toByteArray(),StandardCharsets.UTF_8));
            }
        }finally{c.disconnect();}
    }
    JSONObject heartbeat(JSONObject data)throws Exception{
        byte[] bytes=data.toString().getBytes(StandardCharsets.UTF_8);
        return exchange("POST","/device/v1/state",bytes,bytes.length,null);
    }
}