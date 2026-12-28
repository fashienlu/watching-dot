package dev.watchingdot.wd_android

internal object WdNotificationOwner {
    const val LEGACY = "dev.watchingdot.wd_android"
    const val REACT = "dev.watchingdot.wd_android.public"
    private const val PRIVATE = "dev.watchingdot.wd_android.react"
    private const val COMPONENT = "dev.watchingdot.wd_android.WdNotificationListener"

    // Live policy: only the package with an enabled delivery worker can inspect extras.
    fun mayInspect(host:String,source:String,powered:Boolean,flattenedEnabled:String?=null):Boolean =
        powered && source.isNotBlank() && source!=LEGACY && source!=REACT && source!=PRIVATE && mayDeliver(host,flattenedEnabled,powered)

    fun mayDeliver(host:String,flattenedEnabled:String?,powered:Boolean):Boolean =
        powered && (host==LEGACY || (host==REACT && shouldForwardReact("android",flattenedEnabled,powered)))

    // Only the exact React listener can take over, and it never overlaps the legacy listener.
    fun shouldForwardReact(source: String, flattenedEnabled: String?, powered: Boolean): Boolean {
        if (!powered || source.isBlank() || source == LEGACY || source == REACT || source == PRIVATE || flattenedEnabled == null) return false
        val listenerPackages = flattenedEnabled.split(':').mapNotNull { flat ->
            val parts = flat.split('/', limit = 2)
            if (parts.size != 2) return@mapNotNull null
            val host = parts[0]
            val cls = if (parts[1].startsWith('.')) host + parts[1] else parts[1]
            if (cls == COMPONENT) host else null
        }.toSet()
        return REACT in listenerPackages && LEGACY !in listenerPackages && PRIVATE !in listenerPackages
    }
}
