package dev.watchingdot.wd_android;
/** Serializes the check-to-register gap without holding the notification queue lock across network I/O. */
public final class WdWakeGate<T> {
    private long generation;
    private T registered;
    public synchronized long generation(){return generation;}
    public synchronized boolean register(T connection,long expected){
        if(expected!=generation)return false;
        registered=connection;return true;
    }
    public synchronized T signal(){
        generation++;T old=registered;registered=null;return old;
    }
    public synchronized void leave(T connection){if(registered==connection)registered=null;}
    public synchronized T clear(){generation++;T old=registered;registered=null;return old;}
}

