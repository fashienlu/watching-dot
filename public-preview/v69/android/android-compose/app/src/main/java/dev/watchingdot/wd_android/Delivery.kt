package dev.watchingdot.wd_android

import android.content.SharedPreferences
import java.text.SimpleDateFormat
import java.util.Locale
import java.util.TimeZone

internal object Delivery {
    const val RETRY_KEY = "notification-retry-at"
    fun transient(status: Int) = status == 429 || status in 500..599

    // Retry-After can be delta seconds or an HTTP-date. Use persisted wall time across reboots.
    fun deadline(now: Long, value: String?): Long {
        val raw = value?.trim().orEmpty()
        val seconds = raw.toLongOrNull()
        if (seconds != null && seconds >= 0) {
            return now + seconds.coerceAtMost((Long.MAX_VALUE - now) / 1000) * 1000
        }
        val date = runCatching {
            SimpleDateFormat("EEE, dd MMM yyyy HH:mm:ss zzz", Locale.US).apply {
                timeZone = TimeZone.getTimeZone("GMT")
                isLenient = false
            }.parse(raw)?.time
        }.getOrNull()
        return date?.coerceAtLeast(now) ?: (now + 30_000L)
    }

    fun rememberLimit(store: SharedPreferences, code: Int, header: String?, now: Long) {
        if (code != 429 && (code != 503 || header == null)) return
        val until = maxOf(store.getLong(RETRY_KEY, 0L), deadline(now, header))
        check(store.edit().putLong(RETRY_KEY, until).commit())
    }

    fun checkAllowed(store: SharedPreferences, now: Long) {
        val until = store.getLong(RETRY_KEY, 0L)
        if (until > now) throw WdClient.TransportError(429, until)
    }

    /** Do not abandon an acknowledged request when the foreground takes priority mid-flight. */
    inline fun <T> consumeWhile(rows:Iterable<T>,active:()->Boolean,commit:(T)->Unit):Int {
        var completed=0
        for(row in rows){
            if(!active())break
            commit(row)
            completed++
        }
        return completed
    }

    inline fun drain(active: () -> Boolean, batch: () -> Boolean) {
        while (active() && batch()) {
            // A nonempty remainder means progress. Only a failed request needs rescheduling.
        }
    }
}
