package ae.heej.nearlink

import android.content.Context
import androidx.core.content.edit
import java.net.HttpURLConnection
import java.net.URL
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import org.json.JSONObject

enum class UpdateOutcome { UP_TO_DATE, FAILED }

/**
 * What the screen shows about updates. [available] is the newest released version when it is newer
 * than the installed one; [dismissed] hides the banner for that version only.
 */
data class UpdateState(
    val autoCheck: Boolean = true,
    val checking: Boolean = false,
    val available: String? = null,
    val dismissed: Boolean = false,
    val outcome: UpdateOutcome? = null,
)

/** Parses `1.2.3` or `v1.2.3`; anything else (pre-release suffixes, empty parts) is rejected. */
internal fun parseVersion(text: String): List<Long>? {
    val trimmed = text.trim().removePrefix("v").removePrefix("V")
    val parts = trimmed.split('.').map { part ->
        if (part.isEmpty() || part.length > 9 || !part.all { it in '0'..'9' }) return null
        part.toLong()
    }
    return parts.takeIf { it.size in 1..4 }
}

/** Whether [candidate] is a strictly higher version than [current]; unparsable input is never newer. */
internal fun isNewerVersion(candidate: String, current: String): Boolean {
    val a = parseVersion(candidate) ?: return false
    val b = parseVersion(current) ?: return false
    for (i in 0 until maxOf(a.size, b.size)) {
        val x = a.getOrElse(i) { 0L }
        val y = b.getOrElse(i) { 0L }
        if (x != y) return x > y
    }
    return false
}

/** The normalised version of a release tag, or null when the tag is not a plain version. */
internal fun releaseVersion(tag: String?): String? = tag?.let(::parseVersion)?.joinToString(".")

/** The release page for a validated version, built here so the server can't choose where we open. */
internal fun releaseUrl(version: String): String? =
    releaseVersion(version)?.let { "https://github.com/LeeHeoJae/NearLink/releases/tag/$it" }

/**
 * Looks for a newer release on GitHub at most once a day, or when asked. It only reads the latest
 * release tag: nothing is downloaded or installed, the user opens the release page to update.
 */
object UpdateChecker {
    private const val LATEST = "https://api.github.com/repos/LeeHeoJae/NearLink/releases/latest"
    private const val DAY_MS = 24L * 60 * 60 * 1000
    private const val MAX_BODY = 1 shl 20

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val mutableState = MutableStateFlow(UpdateState())
    val state: StateFlow<UpdateState> = mutableState.asStateFlow()

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences("update_check", Context.MODE_PRIVATE)

    private fun installedVersion(context: Context): String =
        context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty()

    /** Restores what the last check found, so the banner survives restarts between daily checks. */
    fun initialize(context: Context) {
        val prefs = prefs(context)
        val seen = prefs.getString("latest", null)
        val available = seen?.takeIf { isNewerVersion(it, installedVersion(context)) }
        mutableState.update {
            it.copy(
                autoCheck = prefs.getBoolean("auto", true),
                available = available,
                dismissed = available != null && prefs.getString("dismissed", null) == available,
            )
        }
    }

    fun checkIfDue(context: Context) {
        val prefs = prefs(context)
        if (!prefs.getBoolean("auto", true)) return
        val now = System.currentTimeMillis()
        val last = prefs.getLong("last_check", 0L)
        // A clock set back must not stall checks for good.
        if (last in 1..now && now - last < DAY_MS) return
        check(context, manual = false)
    }

    fun check(context: Context, manual: Boolean = true) {
        val app = context.applicationContext
        // update{} is atomic, so a concurrent setAutoCheck() or dismiss() is never overwritten.
        var started = false
        mutableState.update { if (it.checking) it else { started = true; it.copy(checking = true, outcome = null) } }
        if (!started) return
        scope.launch {
            // Whatever goes wrong, `checking` must be cleared or the button stays disabled for good.
            val installed = try { installedVersion(app) } catch (_: Exception) { null }
            val latest = installed?.let { try { fetchLatest(it) } catch (_: Exception) { null } }
            if (latest != null) prefs(app).edit { putString("latest", latest).putLong("last_check", System.currentTimeMillis()) }
            // `latest` is only non-null when `installed` is, so the comparison needs no extra check.
            val available = latest?.takeIf { isNewerVersion(it, installed.orEmpty()) }
            val dismissed = available != null && prefs(app).getString("dismissed", null) == available
            mutableState.update {
                it.copy(
                    checking = false,
                    available = available,
                    dismissed = dismissed,
                    // A failed background check stays silent; only a manual one reports back.
                    outcome = when {
                        !manual -> null
                        latest == null -> UpdateOutcome.FAILED
                        available == null -> UpdateOutcome.UP_TO_DATE
                        else -> null
                    },
                )
            }
        }
    }

    fun setAutoCheck(context: Context, enabled: Boolean) {
        prefs(context).edit { putBoolean("auto", enabled) }
        mutableState.update { it.copy(autoCheck = enabled) }
    }

    fun dismiss(context: Context) {
        val version = mutableState.value.available ?: return
        prefs(context).edit { putString("dismissed", version) }
        mutableState.update { if (it.available == version) it.copy(dismissed = true) else it }
    }

    private fun fetchLatest(installed: String): String? {
        val connection = URL(LATEST).openConnection() as HttpURLConnection
        try {
            connection.connectTimeout = 10_000
            connection.readTimeout = 10_000
            connection.setRequestProperty("Accept", "application/vnd.github+json")
            connection.setRequestProperty("User-Agent", "NearLink/$installed")
            if (connection.responseCode != HttpURLConnection.HTTP_OK) return null
            val body = connection.inputStream.use { stream ->
                val out = java.io.ByteArrayOutputStream()
                val buffer = ByteArray(8192)
                while (true) {
                    val n = stream.read(buffer)
                    if (n < 0) break
                    out.write(buffer, 0, n)
                    if (out.size() > MAX_BODY) return null
                }
                out.toString(Charsets.UTF_8.name())
            }
            return releaseVersion(JSONObject(body).optString("tag_name"))
        } finally {
            connection.disconnect()
        }
    }
}
