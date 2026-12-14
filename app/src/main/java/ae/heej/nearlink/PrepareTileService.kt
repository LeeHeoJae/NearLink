package ae.heej.nearlink

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/**
 * Quick Settings shortcut for "Prepare to connect". It opens the app rather than starting the service
 * directly, so permission prompts, Bluetooth-off fixes and the countdown stay visible.
 */
class PrepareTileService : TileService() {
    companion object {
        /** Asks the system to bind the tile if it is not listening yet; a listening tile follows the state itself. */
        fun refresh(context: Context) {
            try { requestListeningState(context, ComponentName(context, PrepareTileService::class.java)) }
            catch (_: Exception) { }
        }
    }

    private var listening: CoroutineScope? = null

    /** While the panel shows the tile, it follows the preparation so it never claims one that ended. */
    override fun onStartListening() {
        listening?.cancel()
        listening = MainScope().apply {
            launch {
                BridgeStatus.state.map { it.preparationState == PreparationState.OPEN }.distinctUntilChanged().collect(::show)
            }
        }
    }

    override fun onStopListening() {
        listening?.cancel()
        listening = null
    }

    private fun show(preparing: Boolean) {
        qsTile?.apply {
            // The manifest label follows the system language; this one follows the app's own language.
            label = getString(R.string.prepare_to_connect)
            state = if (preparing) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
            if (Build.VERSION.SDK_INT >= 29) subtitle = if (preparing) getString(R.string.tile_subtitle_preparing) else null
            updateTile()
        }
    }

    @SuppressLint("StartActivityAndCollapseDeprecated")
    override fun onClick() {
        val intent = Intent(this, MainActivity::class.java)
            .setAction(MainActivity.ACTION_PREPARE_FROM_TILE)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(PendingIntent.getActivity(this, 0, intent,
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(intent)
        }
    }
}
