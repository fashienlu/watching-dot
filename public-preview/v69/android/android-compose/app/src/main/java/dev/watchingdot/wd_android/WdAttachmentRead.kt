package dev.watchingdot.wd_android

import java.io.ByteArrayOutputStream
import java.io.InputStream

/** Limits apply to the existing v1 manual-file protocol, not to clipboard sync. */
internal object WdAttachmentRead {
    const val MAX_V1_BYTES = 8 * 1024 * 1024
    internal class TooLarge : Exception()
    internal class Empty : Exception()

    fun validateKnownSize(size: Long) {
        if (size > MAX_V1_BYTES) throw TooLarge()
    }

    fun read(source: InputStream, checkpoint: () -> Unit = {}): ByteArray = source.use { input ->
        val bytes = ByteArrayOutputStream()
        val buffer = ByteArray(8192)
        while (true) {
            checkpoint()
            val remaining = MAX_V1_BYTES - bytes.size()
            val n = input.read(buffer, 0, minOf(buffer.size, remaining + 1))
            if (n < 0) break
            check(n > 0) { "File stream stopped making progress" }
            if (n > remaining) throw TooLarge()
            bytes.write(buffer, 0, n)
        }
        checkpoint()
        if (bytes.size() == 0) throw Empty()
        bytes.toByteArray()
    }
}
