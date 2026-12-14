package ae.heej.nearlink

import java.util.UUID

/** GATT identifiers shared by the sending and the receiving service. The Windows client mirrors them in `protocol.rs`. */
internal object BleIds {
    val BAS: UUID = UUID.fromString("0000180f-0000-1000-8000-00805f9b34fb")
    val LEVEL: UUID = UUID.fromString("00002a19-0000-1000-8000-00805f9b34fb")
    val STATUS: UUID = UUID.fromString("00002bed-0000-1000-8000-00805f9b34fb")
    val CCC: UUID = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")
    val HANDSHAKE: UUID = UUID.fromString("734b7301-53b1-4cf0-8d2e-d4b5c742b65b")
    val SESSION: UUID = UUID.fromString("734b7302-53b1-4cf0-8d2e-d4b5c742b65b")
}

/** How long the BLE services wait before acting. Other timing rules live in [RecoveryTiming] and [NotificationRecovery]. */
internal object BleTimings {
    /** How long a new device may connect after "prepare to connect". */
    const val PREPARATION_WINDOW_MS = 120_000L
    /** Adding a device waits no longer than the other device stays prepared. */
    const val PAIRING_TIMEOUT_MS = PREPARATION_WINDOW_MS
    /** Without a peer heartbeat for this long, a bridge that has no saved peer stops. */
    const val PEER_LEASE_MS = 120_000L
    const val NOTIFICATION_TIMEOUT_MS = 15_000L
    /** Lets the peer finish its stop request before its connection is removed. */
    const val PEER_REMOVAL_DELAY_MS = 300L

    const val HEARTBEAT_MS = 30_000L
    const val STOP_TIMEOUT_MS = 3_000L
    const val OPERATION_TIMEOUT_MS = 20_000L
    const val SCAN_TIMEOUT_MS = 15_000L
    const val RECONNECT_BASE_MS = 5_000L
    const val RECONNECT_MAX_MS = 300_000L

    /** Lets the peer's reply to a recovery request go out before the connection is dropped. */
    const val RECOVERY_START_DELAY_MS = 1_500L
    /** The connection stays down this long so the system rebuilds its battery profile. */
    const val RECOVERY_PAUSE_MS = 15_000L
    const val RECOVERY_RETRY_MS = 1_000L
}

internal fun ByteArray?.diagnosticValue(): String =
    this?.joinToString(":") { "%02x".format(it.toInt() and 0xff) } ?: "null"
