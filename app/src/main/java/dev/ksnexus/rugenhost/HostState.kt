package dev.ksnexus.rugenhost

import android.os.Handler
import android.os.Looper

/** What the service is doing, for the screen. Listeners run on the main thread. */
object HostState {
    private const val LOG_LINES = 400
    private val main = Handler(Looper.getMainLooper())
    private val lines = ArrayDeque<String>()
    private val listeners = mutableSetOf<(HostStatus) -> Unit>()

    @Volatile var status = HostStatus()
        private set

    fun publish(next: HostStatus) {
        main.post {
            status = next
            listeners.toList().forEach { it(next) }
        }
    }

    /** Main thread only; calls back at once with the current status. */
    fun observe(listener: (HostStatus) -> Unit) {
        listeners += listener
        listener(status)
    }

    fun unobserve(listener: (HostStatus) -> Unit) {
        listeners -= listener
    }

    fun log(line: String) = synchronized(lines) {
        lines.addLast(line)
        while (lines.size > LOG_LINES) lines.removeFirst()
    }

    fun logText(): String = synchronized(lines) { lines.joinToString("\n") }
}
