package ae.heej.nearlink

import android.content.Context
import androidx.core.content.edit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Same defaults as the Windows receiver. The threshold range differs: 5–50% here, 1–90% on Windows,
 * and each app clamps or rejects values outside its own range.
 */
data class PeerAlertSettings(val low: Boolean = true, val threshold: Int = 20, val full: Boolean = true)

enum class PeerAlert { LOW, FULL }

/** Raises each alert once, re-arming low 5 points above the threshold and full below 95%. */
internal class AlertLatch {
    private var low = false
    private var full = false

    fun update(level: Int, charging: Boolean?, settings: PeerAlertSettings): PeerAlert? {
        if (level > settings.threshold + 5) low = false
        if (level < 95) full = false
        // Unknown charging still warns once; only a confirmed charge suppresses it.
        if (level <= settings.threshold && charging != true && !low) {
            low = true
            if (settings.low) return PeerAlert.LOW
        }
        if (level == 100 && !full) {
            full = true
            if (settings.full) return PeerAlert.FULL
        }
        return null
    }
}

/** Stores one device's own settings as "low,threshold,full" (for example "1,20,0"). */
internal fun PeerAlertSettings.encode() = "${if (low) 1 else 0},$threshold,${if (full) 1 else 0}"

internal fun decodePeerAlertSettings(text: String?): PeerAlertSettings? {
    val parts = text?.split(',') ?: return null
    if (parts.size != 3) return null
    val threshold = parts[1].toIntOrNull() ?: return null
    return PeerAlertSettings(parts[0] == "1", threshold.coerceIn(5, 50), parts[2] == "1")
}

object PeerAlerts {
    private val mutable = MutableStateFlow(PeerAlertSettings())
    /** Defaults for every device that has no settings of its own. */
    val settings = mutable.asStateFlow()
    private val overridesMutable = MutableStateFlow<Map<String, PeerAlertSettings>>(emptyMap())
    /** Devices that deviate from the defaults, by peer id. */
    val overrides = overridesMutable.asStateFlow()
    private val latches = mutableMapOf<String, AlertLatch>()
    private var loaded = false

    private fun prefs(context: Context) = context.applicationContext.getSharedPreferences("peer_alerts", Context.MODE_PRIVATE)

    @Synchronized fun load(context: Context) {
        if (loaded) return
        val store = prefs(context)
        mutable.value = PeerAlertSettings(store.getBoolean("low", true),
            store.getInt("threshold", 20).coerceIn(5, 50), store.getBoolean("full", true))
        overridesMutable.value = store.all.mapNotNull { (key, value) ->
            if (!key.startsWith(PEER_PREFIX)) return@mapNotNull null
            decodePeerAlertSettings(value as? String)?.let { key.removePrefix(PEER_PREFIX) to it }
        }.toMap()
        loaded = true
    }

    @Synchronized fun save(context: Context, value: PeerAlertSettings) {
        val next = value.copy(threshold = value.threshold.coerceIn(5, 50))
        prefs(context).edit { putBoolean("low", next.low); putInt("threshold", next.threshold); putBoolean("full", next.full) }
        mutable.value = next
    }

    /** Gives one device its own settings, or returns it to the defaults when [value] is null. */
    @Synchronized fun saveFor(context: Context, peerId: String, value: PeerAlertSettings?) {
        load(context)
        val next = value?.copy(threshold = value.threshold.coerceIn(5, 50))
        prefs(context).edit { if (next == null) remove(PEER_PREFIX + peerId) else putString(PEER_PREFIX + peerId, next.encode()) }
        overridesMutable.value = if (next == null) overridesMutable.value - peerId else overridesMutable.value + (peerId to next)
    }

    @Synchronized fun onReading(context: Context, peerId: String, name: String, level: Int, charging: Boolean?) {
        load(context)
        val effective = overridesMutable.value[peerId] ?: mutable.value
        val alert = latches.getOrPut(peerId) { AlertLatch() }.update(level, charging, effective) ?: return
        val text = when (alert) {
            PeerAlert.LOW -> context.getString(R.string.alert_low, level)
            PeerAlert.FULL -> context.getString(R.string.alert_full)
        }
        Notifications.alert(context, peerId, name.ifBlank { context.getString(R.string.selected_device) }, text)
    }

    @Synchronized fun forget(context: Context, peerId: String) {
        latches.remove(peerId)
        saveFor(context, peerId, null)
    }

    private const val PEER_PREFIX = "peer."
}
