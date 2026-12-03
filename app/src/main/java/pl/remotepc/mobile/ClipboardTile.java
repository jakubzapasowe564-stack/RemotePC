package pl.remotepc.mobile;

import android.app.PendingIntent;
import android.content.Intent;
import android.os.Build;
import android.service.quicksettings.Tile;
import android.service.quicksettings.TileService;

public final class ClipboardTile extends TileService {
    @Override public void onStartListening() {
        super.onStartListening();
        Tile tile=getQsTile();
        if (tile!=null) {
            tile.setState(new ClipboardPeer(this).allowed()?Tile.STATE_INACTIVE:Tile.STATE_UNAVAILABLE);
            tile.updateTile();
        }
    }

    @Override public void onClick() {
        if (isLocked()) unlockAndRun(this::openSender);
        else openSender();
    }

    private void openSender() {
        Intent send=new Intent(this,SendCopiedTextActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        if (Build.VERSION.SDK_INT>=34)
            startActivityAndCollapse(PendingIntent.getActivity(this,74,send,PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_ONE_SHOT));
        else startActivityAndCollapse(send);
    }
}
