package dev.watchingdot.wd_android;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.security.*;
import java.text.Normalizer;
import java.util.Locale;
import java.util.*;
import javax.net.ssl.*;

/** One user-selected Android document. Only the host supplies the TLS context and trusted peer. */
final class DirectUpload {
    private static final int BLOCK=256*1024;
    interface Source { InputStream open() throws IOException; }
    interface Authorization { boolean valid(String manifest, String peerPin); }
    final String manifest;
    final int count;
    final long size;
    private final byte[] header;
    static final class Entry {
        final String path; final Source source;
        Entry(String path,Source source){this.path=path;this.source=source;}
    }
    private final List<Entry> entries;
    private final long[] lengths;
    static String hex(byte[] data) {
        final String chars="0123456789ABCDEF";
        StringBuilder s=new StringBuilder(data.length*2);
        for(byte b:data)s.append(chars.charAt((b&255)>>4)).append(chars.charAt(b&15));
        return s.toString();
    }
    private static MessageDigest sha(){
        try{return MessageDigest.getInstance("SHA-256");}
        catch(NoSuchAlgorithmException e){throw new IllegalStateException(e);}
    }
    // Match System.Text.Json's default encoder for this restricted single component.
    static String component(String name) throws IOException {
        if(name==null || name.isEmpty() || name.length()>180 || !name.trim().equals(name) ||
           name.endsWith(".") || !Normalizer.isNormalized(name,Normalizer.Form.NFC) ||
           name.split("\\.",-1)[0].trim().toUpperCase(Locale.ROOT).matches("CON|NUL|PRN|AUX|CONIN\\$|CONOUT\\$|(COM|LPT)[0-9¹²³]"))
            throw new IOException("Unsupported name");
        StringBuilder out=new StringBuilder();
        for(int i=0;i<name.length();i++){
            char c=name.charAt(i);
            if(Character.isISOControl(c) || (c>=0x202a&&c<=0x202e) || (c>=0x2066&&c<=0x2069) || "/\\:*?\"<>|".indexOf(c)>=0 ||
                (Character.isHighSurrogate(c)&&(i+1==name.length()||!Character.isLowSurrogate(name.charAt(i+1)))) ||
                (Character.isLowSurrogate(c)&&(i==0||!Character.isHighSurrogate(name.charAt(i-1)))))
                throw new IOException("Unsafe name");
            if(c>126||c==96||"&+'".indexOf(c)>=0)out.append(String.format(Locale.ROOT,"\\u%04X",(int)c));
            else out.append(c);
        }
        return out.toString();
    }
    DirectUpload(String name,Source source) throws IOException {
        this(Collections.singletonList(new Entry(name,source)));
    }
    DirectUpload(List<Entry> files) throws IOException {
        if(files.isEmpty()||files.size()>4096)throw new IOException("Entry limit");
        entries=new ArrayList<>(files);
        count=entries.size(); lengths=new long[count];
        byte[] block=new byte[BLOCK];
        long total=0;
        StringBuilder items=new StringBuilder("[");
        Set<String> seen=new TreeSet<>(String.CASE_INSENSITIVE_ORDER);
        Set<String> dirs=new HashSet<>();
        for(int i=0;i<count;i++){
            Entry f=entries.get(i);
            String[] parts=f.path.split("/",-1);
            int slash=f.path.lastIndexOf('/');
            if(parts.length>24||f.path.length()>512||!seen.add(f.path)||
                (slash>=0&&!dirs.contains(f.path.substring(0,slash))))throw new IOException("Path conflict");
            StringBuilder safe=new StringBuilder();
            for(String part:parts){if(safe.length()>0)safe.append('/');safe.append(component(part));}
            boolean dir=f.source==null;
            String digest="";
            if(dir)dirs.add(f.path);
            else {
                MessageDigest hash=sha();
                try(InputStream in=f.source.open()){
                    for(int n;(n=in.read(block))!=-1;){
                        if(Thread.currentThread().isInterrupted())throw new InterruptedIOException();
                        if(n==0 || (total+=n)>(64L<<30))throw new IOException("Document limit");
                        hash.update(block,0,n);
                        lengths[i]+=n;
                    }
                }
                digest=hex(hash.digest());
            }
            if(i>0)items.append(',');
            items.append("{\"Path\":\"").append(safe).append("\",\"Size\":").append(lengths[i])
                .append(",\"Hash\":\"").append(digest).append("\",\"Directory\":").append(dir).append('}');
            if(items.length()>1048576)throw new IOException("Header limit");
        }
        size=total;
        items.append(']');
        manifest=hex(sha().digest(items.toString().getBytes(StandardCharsets.UTF_8)));
        header=("{\"Version\":1,\"Items\":"+items+"}").getBytes(StandardCharsets.UTF_8);
        if(header.length>1048576)throw new IOException("Header limit");
    }
    long send(SSLSocket tls,String trustedPeerPin,String enrolledLocalPin,Authorization permission) throws IOException {
        verifySocket(tls,trustedPeerPin,enrolledLocalPin);
        return write(new DataInputStream(tls.getInputStream()),new DataOutputStream(tls.getOutputStream()),trustedPeerPin,permission);
    }
    static void authenticate(SSLSocket tls,String trustedPeerPin,String enrolledLocalPin) throws IOException {
        if(!tls.getUseClientMode() || !"HTTPS".equalsIgnoreCase(tls.getSSLParameters().getEndpointIdentificationAlgorithm()))
            throw new SSLException("Host verification required");
        tls.setSoTimeout(15000);tls.startHandshake();
        verifySocket(tls,trustedPeerPin,enrolledLocalPin);
    }
    static void verifySocket(SSLSocket tls,String trustedPeerPin,String enrolledLocalPin) throws IOException {
        SSLSession session=tls.getSession();
        if(!("TLSv1.3".equals(session.getProtocol())||"TLSv1.2".equals(session.getProtocol())) ||
           session.getLocalCertificates()==null || session.getLocalCertificates().length==0)
            throw new SSLException("Mutual TLS required");
        try{
            if(!hex(sha().digest(session.getPeerCertificates()[0].getEncoded())).equals(trustedPeerPin) ||
               !hex(sha().digest(session.getLocalCertificates()[0].getEncoded())).equals(enrolledLocalPin))
                throw new SSLException("Unbound peer");
        }catch(java.security.cert.CertificateEncodingException e){throw new SSLException(e);}
    }
    private void check(String peer,Authorization permission) throws IOException {
        if(Thread.currentThread().isInterrupted()||!permission.valid(manifest,peer))throw new InterruptedIOException("Transfer revoked");
    }
    private long write(DataInputStream from,DataOutputStream to,String peer,Authorization permission) throws IOException {
        check(peer,permission);
        to.writeLong(header.length);to.write(header);to.flush();
        byte[] block=new byte[BLOCK];
        long sent=0;
        for(int i=0;i<count;i++){
        Source source=entries.get(i).source;
        if(source==null)continue;
        check(peer,permission);
        long size=lengths[i],offset=from.readLong();
        if(offset<0||offset>size)throw new IOException("Invalid offset");
        sent+=size-offset;
        try(InputStream in=source.open()){
            for(long pos=0;pos<size;){
                check(peer,permission);
                int n=in.read(block,0,(int)Math.min(BLOCK,size-pos));
                if(n<=0)throw new EOFException();
                int skip=(int)Math.min(n,Math.max(0L,offset-pos));
                if(skip<n)to.write(block,skip,n-skip);
                pos+=n;
            }
            if(in.read()!=-1)throw new IOException("Document changed");
        }
        to.flush();
        }
        check(peer,permission);
        if(from.readLong()!=1)throw new IOException("Missing commit");
        return sent;
    }
}
