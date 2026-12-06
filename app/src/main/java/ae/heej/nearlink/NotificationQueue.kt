package ae.heej.nearlink

import java.util.UUID

/** A notification waiting to be sent: [key] is the peer and the characteristic. */
internal data class QueuedNotification<P : Any>(val key: Pair<P, UUID>, val value: ByteArray)

/**
 * Notifications that still have to go out, oldest first, one per peer and characteristic. A newer
 * value for the same key replaces the older one but keeps its place, so a slow peer never builds a
 * backlog of stale levels.
 */
internal class NotificationQueue<P : Any> {
    private val queue = linkedMapOf<Pair<P, UUID>, ByteArray>()

    val size: Int get() = queue.size

    fun put(key: Pair<P, UUID>, value: ByteArray) {
        queue[key] = value
    }

    /** Sends what is queued for [peer] after everything else, e.g. once it refused a notification. */
    fun moveToBack(peer: P) {
        val delayed = queue.filterKeys { it.first == peer }
        delayed.keys.forEach { queue.remove(it) }
        queue.putAll(delayed)
    }

    fun removePeer(peer: P) {
        queue.keys.removeAll { it.first == peer }
    }

    fun clear() = queue.clear()

    /** Takes the oldest entry for which [deliverable] is true; entries before it that are not are dropped. */
    fun poll(deliverable: (Pair<P, UUID>) -> Boolean): QueuedNotification<P>? {
        while (queue.isNotEmpty()) {
            val entry = queue.entries.first()
            queue.remove(entry.key)
            if (deliverable(entry.key)) return QueuedNotification(entry.key, entry.value)
        }
        return null
    }
}
