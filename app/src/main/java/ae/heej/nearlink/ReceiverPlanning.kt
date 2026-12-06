package ae.heej.nearlink

import java.util.UUID

/** When and how the receiver tries again after a connection attempt fails. */
internal object ReconnectPolicy {
    private const val BACKOFF_STEPS = 6
    private const val BALANCED_SCAN_ATTEMPTS = 2

    /** Wait before retry number [attempt] (0 for the first): 5 s, doubling up to five minutes. */
    fun delayMs(attempt: Int): Long =
        minOf(BleTimings.RECONNECT_MAX_MS, BleTimings.RECONNECT_BASE_MS shl minOf(attempt, BACKOFF_STEPS))

    /** The first attempts scan in the balanced mode; later ones use low power to spare the radio. */
    fun balancedScan(attempt: Int): Boolean = attempt < BALANCED_SCAN_ATTEMPTS
}

/** One GATT request the receiver makes while it sets up a connection. */
internal enum class SetupStep {
    /** Asks the peer to add this device back, so both sides send to each other. */
    JOIN,
    SESSION_HELLO,
    SESSION_READ,
    READ_LEVEL,
    READ_STATUS,
    SUBSCRIBE_LEVEL,
    SUBSCRIBE_STATUS,
    SESSION_ACK,
}

/**
 * The requests to make once services are discovered, in order. The session handshake wraps the
 * reads and subscriptions: hello and its answer come before any value is trusted, and the
 * acknowledgement only goes out after the notifications are on. Older peers without a session
 * characteristic skip the handshake; a missing status characteristic leaves only the plain level.
 */
internal fun setupPlan(
    hasHandshake: Boolean,
    hasSession: Boolean,
    hasStatus: Boolean,
    levelNotifies: Boolean,
    statusNotifies: Boolean,
): List<SetupStep> = buildList {
    if (hasHandshake) add(SetupStep.JOIN)
    if (hasSession) {
        add(SetupStep.SESSION_HELLO)
        add(SetupStep.SESSION_READ)
    }
    add(SetupStep.READ_LEVEL)
    if (hasStatus) add(SetupStep.READ_STATUS)
    if (levelNotifies) add(SetupStep.SUBSCRIBE_LEVEL)
    if (statusNotifies) add(SetupStep.SUBSCRIBE_STATUS)
    if (hasSession) add(SetupStep.SESSION_ACK)
}

/** What the peer has reported so far, from the level characteristic and the status characteristic. */
internal class PeerValues {
    var level: Int? = null
        private set
    var charging: Boolean? = null
        private set
    var plugged: Boolean? = null
        private set

    fun clear() {
        level = null
        charging = null
        plugged = null
    }

    /**
     * Takes a value that was read or notified. Returns false for a characteristic this does not
     * read or for malformed bytes, and then nothing changes. A status without a level keeps the
     * level that was already known.
     */
    fun accept(uuid: UUID, value: ByteArray): Boolean {
        when (uuid) {
            BleIds.LEVEL -> {
                val received = value.firstOrNull()?.toInt()?.and(255) ?: return false
                if (received !in 0..100) return false
                level = received
            }
            BleIds.STATUS -> {
                val status = BatteryStatusCodec.decode(value) ?: return false
                status.level?.let { level = it }
                charging = status.charging
                plugged = status.plugged
            }
            else -> return false
        }
        return true
    }
}
