package dev.watchingdot.wd_android

/** In-memory, single-use file-picker transaction. Monotonic time only; never persist URI or ticket. */
internal class PickerCoordinator<T:Any> {
    companion object { const val PICK_LIMIT=300_000L; const val QUEUE_LIMIT=30_000L }
    enum class Work { IDLE,AUTO,USER }
    data class Ticket(val power:Long,val seq:Long?,val started:Long)
    data class Selection<T:Any>(val ticket:Ticket,val value:T,val arrived:Long) {
        fun valid(now:Long)=now>=ticket.started && now>=arrived &&
            now-ticket.started<=PICK_LIMIT && now-arrived<=QUEUE_LIMIT
    }
    sealed interface Decision<out T> {
        data class Ready<T:Any>(val selection:Selection<T>):Decision<T>
        data object Queued:Decision<Nothing>
        data object Cancelled:Decision<Nothing>
        data object Expired:Decision<Nothing>
        data object Conflict:Decision<Nothing>
        data object Ignored:Decision<Nothing>
    }
    private var active:Ticket?=null
    private var pending:Selection<T>?=null
    private var resultSeen=false
    val outstanding get()=active!=null||pending!=null

    fun begin(power:Long,seq:Long?,now:Long,work:Work):Boolean{
        if(power<0 || seq!=null && seq<=0 || now<0 || outstanding || work==Work.USER)return false
        active=Ticket(power,seq,now)
        resultSeen=false
        return true
    }
    fun result(value:T?,now:Long,work:Work):Decision<T>{
        val ticket=active
        if(ticket==null){
            if(value==null || resultSeen || pending!=null)return Decision.Ignored
            return Decision.Expired // result delivered after process recreated; no saved ticket.
        }
        active=null
        resultSeen=true
        if(value==null)return Decision.Cancelled
        val chosen=Selection<T>(ticket,value,now)
        if(!chosen.valid(now))return Decision.Expired
        return when(work){
            Work.USER->Decision.Conflict
            Work.IDLE->Decision.Ready(chosen)
            Work.AUTO->{pending=chosen;Decision.Queued}
        }
    }
    fun pendingDelay(now:Long):Long?=pending?.let{
        if(!it.valid(now))0 else minOf(PICK_LIMIT-(now-it.ticket.started),QUEUE_LIMIT-(now-it.arrived))+1
    }
    fun take(now:Long,work:Work):Decision<T>{
        val selection=pending?:return Decision.Ignored
        if(!selection.valid(now)){
            pending=null
            return Decision.Expired
        }
        if(work==Work.AUTO)return Decision.Ignored
        pending=null
        return if(work==Work.USER)Decision.Conflict else Decision.Ready(selection)
    }
}

