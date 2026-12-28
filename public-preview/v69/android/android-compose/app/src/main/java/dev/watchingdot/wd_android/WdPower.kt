package dev.watchingdot.wd_android

import android.app.job.JobScheduler
import android.content.Context
import java.net.HttpURLConnection
import org.json.JSONArray
import org.json.JSONObject

/** One local gate for Watching Dot. Unrelated ADB/VScreen are outside it. */
internal object WdPower {
    private val guard=Any()
    private val connections=mutableSetOf<HttpURLConnection>()
    // Work accepted before a power-off must not resume when power returns.
    @Volatile private var epoch=0L
    private val activeEpoch=ThreadLocal<Long>()
    fun ticket(context:Context):Long=synchronized(guard){if(enabled(context))epoch else -1L}
    fun requireCurrent(context:Context,ticket:Long){
        if(ticket!=epoch || !enabled(context))throw Disabled()
    }
    fun <T> during(context:Context,ticket:Long,block:()->T):T {
        val previous=activeEpoch.get()
        try {
            activeEpoch.set(ticket)
            requireCurrent(context,ticket)
            return block()
        } finally {
            if(previous==null)activeEpoch.remove() else activeEpoch.set(previous)
        }
    }
    private val recent=JSONArray()
    const val PREFS="wd-power"
    const val KEY="enabled"
    fun enabled(context:Context):Boolean=context.getSharedPreferences(PREFS,Context.MODE_PRIVATE).getBoolean(KEY,true)
    internal class Disabled : IllegalStateException("WD is disabled")
    fun requireOn(context:Context){requireCurrent(context,activeEpoch.get()?:epoch)}
    fun set(context:Context,value:Boolean):Boolean {
        val pending=synchronized(guard){
            val prefs=context.getSharedPreferences(PREFS,Context.MODE_PRIVATE)
            check(prefs.edit().putBoolean(KEY,value).commit())
            if(value)emptyList() else connections.toList().also{epoch++;connections.clear()}
        }
        if(!value){
            (context.applicationContext as? WdApp)?.installDirect(null)
            WdMessagingService.stop(context)
            WdNotices.reset(context)
            pending.forEach{runCatching{it.disconnect()}}
            context.getSystemService(JobScheduler::class.java).let{it.cancel(1704);it.cancel(1705);it.cancel(1706)}
        }else WdClient.schedule(context)
        return enabled(context)
    }
    fun enter(context:Context,connection:HttpURLConnection){synchronized(guard){
        requireOn(context);connections.add(connection)
    }}
    fun leave(connection:HttpURLConnection){synchronized(guard){connections.remove(connection)}}
    fun record(context:Context,direction:String,kind:String,size:Int){synchronized(guard){
        if(!enabled(context))return
        if(recent.length()==80)recent.remove(0)
        recent.put(JSONObject().put("direction",direction).put("kind",kind).put("bytes",size).put("at",System.currentTimeMillis()))
    }}
    fun clipboardHistory():String=synchronized(guard){recent.toString()}
}
