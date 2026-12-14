package ae.heej.nearlink

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService

/**
 * Quick Settings shortcut for "Prepare to connect". It opens the app rather than starting the service
 * directly, so permission prompts, Bluetooth-off fixes and the countdown stay visible.
 */
class PrepareTileService : TileService() {
    companion object {
        /** Asks the system to redraw the tile if it is shown, so it never claims an expired preparation. */
        fun refresh(context: Context) {
            try { requestListeningState(context, ComponentName(context, PrepareTileService::class.java)) }
            catch (_: Exception) { }
        }
    }

    override fun onStartListening() {
        qsTile?.apply {
            state = if (BridgeStatus.state.value.preparationState == PreparationState.OPEN) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
            if (Build.VERSION.SDK_INT >= 29) subtitle = if (state == Tile.STATE_ACTIVE) getString(R.string.tile_subtitle_preparing) else null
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
