package dev.watchingdot.wd_android

import org.json.JSONObject

/** Exact Web v33.15 paths. No Key reveal through the mobile session. */
internal object WdConsolePolicy {
    val ids = setOf("webdav","webdav-c","webdav-d","receiver","obs-camera","relay","obs-desktop","obs-notifier","codex-proxy")
    val mainIds = listOf("webdav","receiver","obs-camera","obs-desktop","codex-proxy")
    val metrics = listOf("cpu","memMiB","gpu","vramMiB")
    val actions = listOf("start","stop","restart")
    val devices = listOf("flip","tv","zte")
    private val exactGet=setOf("/api/status","/api/resources/current","/api/release","/api/webdav/mounts",
        "/api/wd/v1/admin/windows-banners","/api/services/obs-camera/native/status",
        "/api/services/obs-camera/native/archive","/api/services/obs-desktop/live/status",
        "/api/codex-proxy/admin","/api/flip/virtual/state")
    fun allowed(method:String,path:String):Boolean {
        if(method=="GET") return path in exactGet || devices.any{path=="/api/device-files/$it/status"} || Regex("^/api/device-files/(flip|tv|zte)/list\\?root=(Download|Documents|Pictures)&path=[A-Za-z0-9%+._~-]*$").matches(path) ||
            Regex("^/api/resources/history\\?metric=([a-zA-Z]+)&minutes=(15|60)$").matchEntire(path)?.groupValues?.get(1)?.let{it in metrics}==true ||
            Regex("^/api/webdav/mounts/[0-9a-f]{24}/contents(?:\\?relative=[A-Za-z0-9%+._~-]+)?$").matches(path)
        if(method=="PUT")return path=="/api/wd/v1/admin/windows-banners"
        if(method!="POST")return false
        return ids.any{path=="/api/services/$it/action"} || listOf("config","statistics","statistics-tips","update-key","revoke-key","delete-key").any{path=="/api/codex-proxy/admin/$it"} ||
            path in setOf("/api/services/obs-camera/native/control","/api/services/obs-desktop/live/control",
                "/api/services/obs-desktop/window","/api/services/obs-desktop/directory","/api/flip/virtual/start","/api/flip/virtual/check","/api/flip/virtual/close") ||
            listOf("start","pause","restart","unregister","register").any{path=="/api/webdav/mounts/$it"}||
            devices.any{path=="/api/$it/reconnect"||path=="/api/$it/diagnostics"}
    }
    fun safeSegment(name:String):Boolean=name.length in 1..180&&!name.startsWith('.')&&name.trim()==name&&name.none{it=='/'||it=='\\'||it.code<32||it.code==127}
    fun deviceList(id:String,root:String,parts:List<String>):String {
        require(id in devices&&root in listOf("Download","Documents","Pictures")&&parts.size<=8&&parts.all(::safeSegment))
        return "/api/device-files/$id/list?root=$root&path="+java.net.URLEncoder.encode(parts.joinToString("/"),"UTF-8")
    }
    fun fileRoute(path:String,upload:Boolean):Boolean {
        val kind=if(upload)"upload" else "download"
        val query=runCatching{path.substringAfter('?', "").split('&').filter{it.isNotEmpty()}.associate{val pair=it.split('=',limit=2);require(pair.size==2);pair[0] to java.net.URLDecoder.decode(pair[1],"UTF-8")}}.getOrNull()?:return false
        fun safeParts(v:String)=v.isEmpty()||v.split('/').size<=16&&v.split('/').all(::safeSegment)
        if(query.containsKey("path")&&!safeParts(query.getValue("path")))return false
        if(query.containsKey("relative")&&(!safeParts(query.getValue("relative"))||query.getValue("relative").isBlank()))return false
        if(query.containsKey("name")&&!safeSegment(query.getValue("name")))return false
        if(Regex("^/api/device-files/(flip|tv|zte)/$kind\\?root=(Download|Documents|Pictures)&path=[A-Za-z0-9%+._~-]*&name=[A-Za-z0-9%+._~-]+"+(if(upload)"&overwrite=0" else "")+"$").matches(path))return true
        return !upload&&Regex("^/api/webdav/mounts/[0-9a-f]{24}/download\\?relative=[A-Za-z0-9%+._~-]+$").matches(path)
    }
    fun keyId(s:String)=s=="legacy-default"||s.matches(Regex("[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}"))
    fun statusName(status:String)=when(status){"healthy","running"->"运行中";"stopped","disabled","inactive"->"未运行";else->"异常"}
    fun conflicts(a:String,b:String)=a==b||(a=="webdav"&&b in setOf("webdav-c","webdav-d"))||(b=="webdav"&&a in setOf("webdav-c","webdav-d"))||(a in setOf("obs-desktop","obs-notifier")&&b in setOf("obs-desktop","obs-notifier"))||(a in setOf("obs-camera","relay")&&b in setOf("obs-camera","relay"))
    enum class ReceiptKind{PENDING,MISMATCH,ERROR,DONE}
    data class ReceiptDecision(val kind:ReceiptKind,val operation:JSONObject?=null)
    private fun validatedOperations(snapshot:JSONObject):List<JSONObject>? {
        val values=snapshot.optJSONArray("operations")?:return null
        val seen=mutableSetOf<String>()
        val rows=mutableListOf<JSONObject>()
        for(i in 0 until values.length()){
            val row=values.optJSONObject(i)?:return null
            val id=row.opt("id") as? String?:return null
            val started=(row.opt("startedAt") as? Number)?.toLong()?:return null
            val at=(row.opt("at") as? Number)?.toLong()?:return null
            if(id !in ids||!seen.add(id)||started<=0||at<started||(row.opt("action") as? String) !in actions||(row.opt("state") as? String) !in listOf("working","done","error"))return null
            rows+=row
        }
        return rows
    }
    fun serviceBlocked(snapshot:JSONObject,id:String):Boolean {
        if(!snapshot.has("operations"))return snapshot.optJSONObject("operation")?.optString("state")=="working"
        val ops=validatedOperations(snapshot)?:return true
        return ops.any{it.optString("state")=="working"&&conflicts(id,it.optString("id"))}
    }
    fun receiptOutcome(snapshot:JSONObject,id:String,action:String,ticketAt:Long):ReceiptDecision {
        val pending=ReceiptDecision(ReceiptKind.PENDING)
        val mismatch=ReceiptDecision(ReceiptKind.MISMATCH)
        val op=if(snapshot.has("operations")){
            val rows=validatedOperations(snapshot)?:return mismatch
            rows.firstOrNull{it.optString("id")==id}?:return pending
        }else snapshot.optJSONObject("operation")?:return pending
        if(op.optLong("at")<ticketAt)return pending
        if(snapshot.has("operations")&&op.optLong("startedAt")!=ticketAt){
            return if(op.optLong("startedAt")<ticketAt)pending else mismatch
        }
        if(op.optString("id")!=id||op.optString("action")!=action)return mismatch
        if(op.optString("state")=="error")return ReceiptDecision(ReceiptKind.ERROR,op)
        if(op.optString("state")!="done")return pending
        val rows=snapshot.optJSONArray("services")?:return pending
        val actual=(0 until rows.length()).mapNotNull{rows.optJSONObject(it)}.firstOrNull{it.optString("id")==id}?:return pending
        if(snapshot.optLong("at")<op.optLong("at")||statusName(actual.optString("status"))!=(if(action=="stop")"未运行" else "运行中"))return pending
        return ReceiptDecision(ReceiptKind.DONE,op)
    }
    fun actionAllowed(snapshot:JSONObject,id:String,action:String,now:Long):Boolean {
        if(id !in ids||action !in actions||snapshot.has("error")&&!snapshot.isNull("error")||
            serviceBlocked(snapshot,id))return false
        val at=snapshot.optLong("at",0)
        if(at<=0||now-at>=20000||at-now>=5000)return false
        val rows=snapshot.optJSONArray("services")?:return false
        val row=(0 until rows.length()).mapNotNull{rows.optJSONObject(it)}.firstOrNull{it.optString("id")==id}?:return false
        val native=id=="obs-camera"&&row.optString("mode")=="zte-native"
        val controls=snapshot.optJSONArray("controls")
        if(!native&&(controls==null||(0 until controls.length()).none{controls.optString(it)==id}))return false
        if(row.optBoolean("controlPending"))return false
        val state=statusName(row.optString("status"))
        if(if(action=="start")state!="未运行" else state!="运行中")return false
        val parent=if(id=="relay")"obs-camera" else row.optString("parentId")
        return action=="stop"||parent.isBlank()||(id=="obs-notifier"&&action=="start")||
            (0 until rows.length()).mapNotNull{rows.optJSONObject(it)}.any{it.optString("id")==parent&&it.optString("status")=="healthy"}
    }
    fun mediaAllowed(action:String,data:JSONObject,native:Boolean):Boolean{
        if(data.optBoolean("stale")||!data.has("enabled")||data.opt("enabled") !is Boolean)return false
        return if(!native) action in listOf("on","off")&&data.optBoolean("enabled")==(action=="off")
        else action in actions&&data.optBoolean("online")&&data.optString("capture").isNotBlank()&&
            data.optString("capture")!="offline"&&data.has("pending")&&data.isNull("pending")&&data.optBoolean("enabled")==(action!="start")
    }
}


