package wd.monitor;

import java.util.function.Consumer;
import org.json.JSONObject;

final class GatewayControl implements AutoCloseable {
    record State(String phase, boolean enabled, Integer temp, Integer thermal, int queued) {}
    record Command(String id,String action) {}
    record Receipt(String id,String outcome) {}
    private final PrivateGateway remote;
    private final Consumer<Command> request;
    private final Thread worker;
    private volatile State state=new State("waiting-safe",true,null,null,0);
    private volatile Receipt receipt;
    private volatile boolean keep=true,online=false;
    private String dispatched;
    GatewayControl(PrivateGateway remote,Consumer<Command> request){
        this.remote=remote;this.request=request;
        worker=new Thread(this::loop,"zte-remote-control");worker.start();
    }
    boolean online(){return online;}
    void update(State s){state=s;}
    void acknowledge(Command c,boolean ok){receipt=new Receipt(c.id(),ok?"accepted":"failed");}
    @Override public void close(){keep=false;worker.interrupt();}
    private void loop(){
        while(keep){
            State s=state;
            try{
                JSONObject data=new JSONObject();
                data.put("phase",s.phase());data.put("enabled",s.enabled());
                data.put("temp",s.temp()!=null?s.temp()/10d:JSONObject.NULL);
                data.put("thermal",s.thermal()!=null?s.thermal():JSONObject.NULL);
                data.put("queued",s.queued());
                Receipt ack=receipt;
                if(ack!=null)data.put("ack",new JSONObject().put("id",ack.id()).put("outcome",ack.outcome()));
                JSONObject reply=remote.heartbeat(data);
                online=true;
                JSONObject cmd=reply.optJSONObject("command");
                if(cmd!=null&&keep){
                    String id=cmd.optString("id"),act=cmd.optString("action");
                    if(!id.equals(dispatched)&&id.matches("[a-f0-9-]{36}")&&
                        ("start".equals(act)||"stop".equals(act)||"restart".equals(act))){
                        dispatched=id;request.accept(new Command(id,act));
                    }
                }
            }catch(Exception ignored){online=false;}
            try{Thread.sleep(online?2500:5000);}catch(InterruptedException ignored){}
        }
    }
}