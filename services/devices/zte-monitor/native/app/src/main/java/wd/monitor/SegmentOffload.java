package wd.monitor;


import java.io.*;
import java.security.MessageDigest;
import java.util.Arrays;
import java.util.Comparator;
import java.util.regex.Pattern;
import org.json.JSONObject;

final class SegmentOffload implements AutoCloseable {
    static final long MAX=1400L*1024*1024;
    private static final Pattern NAME=Pattern.compile("[0-9]{8}-[0-9]{6}-[a-f0-9]{8}\\.mp4");
    private final File archive, confirmed;
    private final PrivateGateway remote;
    private final long enrolledAt;
    private volatile boolean keep=true;
    private final Thread worker;
    private volatile int queued;
    private volatile String status="归档等待";
    private final byte[] data=new byte[PrivateGateway.CHUNK];

    SegmentOffload(File archive,File confirmed,PrivateGateway remote,long enrolledAt){
        this.archive=archive;this.confirmed=confirmed;this.remote=remote;this.enrolledAt=enrolledAt;
        worker=new Thread(this::loop,"zte-archive-upload");worker.start();
    }
    int queued(){return queued;}
    String status(){return status;}
    @Override public void close(){keep=false;worker.interrupt();}
    private File[] pending(){
        File[] xs=archive.listFiles(f->f.isFile()&&f.lastModified()>=enrolledAt&&NAME.matcher(f.getName()).matches());
        if(xs==null)return new File[0];
        return Arrays.stream(xs).filter(f->!new File(confirmed,f.getName()+".ok").isFile())
            .sorted(Comparator.comparing(File::getName)).toArray(File[]::new);
    }
    private void nap(long ms){
        try{Thread.sleep(ms);}catch(InterruptedException ignored){}
    }
    private void loop(){
        long delay=5000;
        while(keep){
            File[] xs=pending();queued=xs.length;
            if(xs.length==0){status="归档已同步";nap(5000);continue;}
            try{
                if(!confirmed.exists()&&!confirmed.mkdirs()&&!confirmed.isDirectory())throw new IOException("missing receipt directory");
                transfer(xs[0]);
                delay=5000;
            }catch(Exception bad){
                if(!keep)break;
                status="归档待重试 · 本地原件保留";
                nap(delay);delay=Math.min(120000,delay*2);
            }
        }
    }
    private String calculate(File file)throws Exception{
        MessageDigest digest=MessageDigest.getInstance("SHA-256");
        try(InputStream in=new FileInputStream(file)){
            int n;while(keep&&(n=in.read(data,0,65536))!=-1)digest.update(data,0,n);
        }
        if(!keep)throw new IOException("cancelled");
        StringBuilder hex=new StringBuilder(64);
        for(byte b:digest.digest()){hex.append(Character.forDigit((b>>4)&15,16));hex.append(Character.forDigit(b&15,16));}
        return hex.toString();
    }
    private void transfer(File file)throws Exception{
        long size=file.length(),mtime=file.lastModified();
        if(size<128||size>MAX)throw new IOException("unsupported segment size");
        String hash=calculate(file);
        String p="/device/v1/archive/"+hash+"/"+size;
        JSONObject existing=remote.exchange("GET",p,null,0,null);
        long offset=verifiedOffset(existing,hash,size);
        if(!existing.getBoolean("confirmed")){
            status="归档正在传输";
            try(RandomAccessFile local=new RandomAccessFile(file,"r")){
                local.seek(offset);
                while(keep&&offset<size){
                    int n=(int)Math.min(data.length,size-offset);local.readFully(data,0,n);
                    JSONObject reply=remote.exchange("PUT",p,data,n,offset);
                    long next=verifiedOffset(reply,hash,size);
                    if(next<=offset||!keep||file.length()!=size||file.lastModified()!=mtime)throw new IOException("archive not advanced");
                    offset=next;local.seek(offset);
                }
            }
            if(!keep||file.length()!=size||file.lastModified()!=mtime)throw new IOException("cancelled or changed");
            existing=remote.exchange("POST",p+"/commit",null,0,null);
        }
        if(!existing.getBoolean("confirmed")||verifiedOffset(existing,hash,size)!=size)
            throw new IOException("Big receipt not confirmed");
        // Original is deliberately retained. The local marker only suppresses redundant transfers.
        File receipt=new File(confirmed,file.getName()+".ok"),tmp=new File(confirmed,file.getName()+".pending");
        try(FileOutputStream f=new FileOutputStream(tmp)){
            f.write((hash+" "+size).getBytes(java.nio.charset.StandardCharsets.US_ASCII));f.getFD().sync();
        }
        if(!tmp.renameTo(receipt)&&!receipt.isFile())throw new IOException("local receipt failed");
        status="分段已收到 Big 确认";
    }
    private static long verifiedOffset(JSONObject o,String hash,long size)throws Exception{
        long offset=o.getLong("offset");
        if(!hash.equals(o.getString("sha256"))||offset<0||offset>size||o.getBoolean("confirmed")&&offset!=size)
            throw new IOException("invalid archive receipt");
        return offset;
    }
}