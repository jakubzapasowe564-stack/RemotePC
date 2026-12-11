package pl.remotepc.mobile

import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService

class ClipboardTile : TileService() {
    override fun onStartListening() {
        super.onStartListening()
        qsTile?.apply {
            state = if (ClipboardPeer(this@ClipboardTile).allowed()) Tile.STATE_INACTIVE else Tile.STATE_UNAVAILABLE
            updateTile()
        }
    }

    override fun onClick() {
        if (isLocked) unlockAndRun(::openSender) else openSender()
    }

    @Suppress("DEPRECATION")
    private fun openSender() {
        val intent = Intent(this, SendCopiedTextActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (Build.VERSION.SDK_INT >= 34) {
            val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_ONE_SHOT
            startActivityAndCollapse(PendingIntent.getActivity(this, 74, intent, flags))
        } else {
            startActivityAndCollapse(intent)
        }
    }
}
