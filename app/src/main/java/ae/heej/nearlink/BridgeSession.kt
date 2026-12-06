package ae.heej.nearlink

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.content.edit

/** User intent is persisted separately from historical readings and live service state. */
object BridgeSession {
    private fun prefs(context: Context) = context.getSharedPreferences("bridge_session", Context.MODE_PRIVATE)

    /**
     * The saved peers, kept in memory after the first read. GATT callbacks ask for this on every
     * request, and only this object writes the preference, so the copy cannot go stale.
     */
    private var peerCache: Set<String>? = null

    /** Migrate the old single-peer preference once, without re-enabling a stopped peer. */
    @Synchronized fun savedPeers(context: Context): Set<String> {
        peerCache?.let { return it }
        val store = prefs(context)
        if (!store.contains("peers_v2")) {
            val old = store.getString("address", null)
            val peers = if (store.getBoolean("enabled", false) && old != null) setOf(old) else emptySet()
            store.edit().putStringSet("peers_v2", peers).commit()
        }
        return store.getStringSet("peers_v2", emptySet())!!.toSet().also { peerCache = it }
    }

    fun savedPeer(context: Context): String? = savedPeers(context).firstOrNull()
    fun contains(context: Context, address: String): Boolean = savedPeers(context).any { it.equals(address, true) }

    /** Windows receives this device's battery without advertising a battery of its own. */
    fun sendsOnlyTo(context: Context, address: String): Boolean =
        prefs(context).getBoolean("${address.uppercase(java.util.Locale.ROOT)}.send_only", false)

    fun receivingPeers(context: Context): Set<String> = savedPeers(context).filterNot { sendsOnlyTo(context, it) }.toSet()

    @Synchronized fun removePeer(context: Context, address: String) {
        val remaining = savedPeers(context).filterNot { it.equals(address, true) }.toSet()
        prefs(context).edit().putStringSet("peers_v2", remaining).commit()
        peerCache = remaining
    }

    /** Drops every stored intent for a device the user removed from the list. */
    @Synchronized fun forget(context: Context, address: String) {
        removePeer(context, address)
        prefs(context).edit { remove("${address.uppercase(java.util.Locale.ROOT)}.send_only") }
    }

    fun hasPermissions(context: Context): Boolean = if (Build.VERSION.SDK_INT >= 31) {
        listOf(Manifest.permission.BLUETOOTH_CONNECT, Manifest.permission.BLUETOOTH_SCAN,
            Manifest.permission.BLUETOOTH_ADVERTISE).all { context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }
    } else context.checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED

    @Synchronized fun start(context: Context, address: String, receiveBattery: Boolean = !sendsOnlyTo(context, address)) {
        val normalized = address.uppercase(java.util.Locale.ROOT)
        val wasReceiving = contains(context, normalized) && !sendsOnlyTo(context, normalized)
        context.getSharedPreferences("bridge_peer_readings", Context.MODE_PRIVATE).edit()
            .remove("$normalized.stop_unconfirmed").apply()
        val peers = savedPeers(context) + normalized
        prefs(context).edit().putStringSet("peers_v2", peers)
            .putString("address", normalized).putBoolean("enabled", true)
            .putBoolean("$normalized.send_only", !receiveBattery).remove("stop_notice").commit()
        peerCache = peers
        context.startForegroundService(Intent(context, BatteryService::class.java))
        if (receiveBattery) {
            context.startForegroundService(Intent(context, ReceiverService::class.java).putExtra("address", address))
        } else if (wasReceiving) {
            context.startForegroundService(Intent(context, ReceiverService::class.java)
                .setAction(ReceiverService.ACTION_SEND_ONLY).putExtra("address", address))
        }
        if (!receiveBattery) {
            val name = context.getSharedPreferences("bridge_peer_readings", Context.MODE_PRIVATE)
                .getString("$normalized.name", null) ?: context.getString(R.string.windows_pc)
            BridgeStatus.sendOnly(context, normalized, name)
        }
    }

    /** Committed like every other change to the peer list, so a killed process cannot restore peers. */
    @Synchronized fun disable(context: Context) {
        prefs(context).edit().putBoolean("enabled", false).putStringSet("peers_v2", emptySet()).commit()
        peerCache = emptySet()
    }

    fun requestStop(context: Context, address: String? = null) {
        val targets = if (address == null) savedPeers(context) else setOf(address)
        if (targets.isEmpty()) { stop(context); return }
        // Commit local intent first so process death cannot silently restore a stopped peer.
        val receiverTargets = targets.filterNot { sendsOnlyTo(context, it) }
        targets.forEach { target ->
            removePeer(context, target)
            BridgeStatus.peerStopped(context, target, confirmed = false)
        }
        if (receiverTargets.isEmpty()) {
            if (savedPeers(context).isEmpty()) stop(context)
            return
        }
        try {
            receiverTargets.forEach { target ->
                context.startForegroundService(Intent(context, ReceiverService::class.java)
                    .setAction(ReceiverService.ACTION_STOP_PEER).putExtra("address", target))
            }
        } catch (_: Exception) {
            targets.forEach { removePeer(context, it) }
            if (savedPeers(context).isEmpty()) stop(context)
        }
    }

    internal fun stopNotice(context: Context): String? = prefs(context).getString("stop_notice", null)

    fun stop(context: Context) {
        disable(context)
        context.stopService(Intent(context, BatteryService::class.java))
        context.stopService(Intent(context, ReceiverService::class.java))
    }
}
