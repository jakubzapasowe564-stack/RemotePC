package pl.remotepc.mobile;

import android.app.*;
import android.content.*;
import android.content.pm.ServiceInfo;
import android.os.*;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONObject;

/** Receives changes from the paired PC. Android permits writing, while reading requires focus. */
public final class ClipboardSyncService extends Service {
    private static final String STOP = "pl.remotepc.mobile.STOP_CLIPBOARD";
    private static final int NOTICE = 87;
    private final Handler timer = new Handler(Looper.getMainLooper());
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private ClipboardPeer peer;
    private volatile LanWire connection;
    private volatile boolean ended;
    private String identity = "", previous;
    private boolean started, busy, initialized;
    private int failures;
    static String lastReceived;

    private final Runnable tick = new Runnable() {
        public void run() {
            if (ended) return;
            if (!peer.background()) { stopSelf(); return; }
            if (getSystemService(PowerManager.class).isInteractive()) check();
            timer.postDelayed(this,failures==0?2800:6500);
        }
    };

    @Override public IBinder onBind(Intent intent) { return null; }

    @Override public void onCreate() {
        super.onCreate();
        peer = new ClipboardPeer(this);
    }

    @Override public int onStartCommand(Intent intent,int flags,int id) {
        if (intent!=null&&STOP.equals(intent.getAction())) {
            peer.settings.edit().putBoolean(ClipboardPeer.BACKGROUND,false).apply();
            stopSelf();
            return START_NOT_STICKY;
        }
        if (!started) {
            NotificationManager manager = getSystemService(NotificationManager.class);
            manager.createNotificationChannel(new NotificationChannel("clipboard","Schowek RemotePC",NotificationManager.IMPORTANCE_LOW));
            PendingIntent open = PendingIntent.getActivity(this,0,new Intent(this,MainActivity.class),PendingIntent.FLAG_IMMUTABLE);
            PendingIntent stop = PendingIntent.getService(this,0,new Intent(this,ClipboardSyncService.class).setAction(STOP),PendingIntent.FLAG_IMMUTABLE);
            PendingIntent send=PendingIntent.getActivity(this,75,new Intent(this,SendCopiedTextActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                PendingIntent.FLAG_IMMUTABLE);
            Notification notification = new Notification.Builder(this,"clipboard")
                .setSmallIcon(android.R.drawable.stat_notify_sync)
                .setContentTitle("RemotePC · schowek w tle")
                .setContentText("Odbieranie tekstu ze sparowanego komputera")
                .setContentIntent(open).setOngoing(true).setOnlyAlertOnce(true)
                .addAction(new Notification.Action.Builder(null,"Wyślij schowek na PC",send).build())
                .addAction(new Notification.Action.Builder(null,"Zatrzymaj",stop).build())
                .build();
            if (Build.VERSION.SDK_INT>=29) startForeground(NOTICE,notification,ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE);
            else startForeground(NOTICE,notification);
            started=true;
        }
        timer.removeCallbacks(tick);
        timer.post(tick);
        return START_NOT_STICKY;
    }

    private void check() {
        if (busy) return;
        String token=peer.token(), last=previous;
        boolean changed=!identity.equals(token);
        boolean rediscover=failures>0&&failures%3==0;
        busy=true;
        worker.execute(()->{
            String received=null;
            boolean ok=false;
            try {
                if (ended||!peer.background()) return;
                if (changed) disconnect();
                if (connection==null) connection=peer.connect(rediscover);
                if (ended||!peer.background()) return;
                JSONObject result=peer.exchange(connection,token,"clipWatch","previous",changed?null:last);
                if (result.has("text")) received=result.getString("text");
                ok=true;
            } catch (Exception ignored) {
                disconnect();
            } finally {
                if (ended) disconnect();
                String value=received;
                boolean success=ok;
                timer.post(()->complete(token,value,success));
            }
        });
    }

    private void complete(String token,String value,boolean success) {
        busy=false;
        if (ended||!peer.background()||!token.equals(peer.token())) return;
        failures=success?0:failures+1;
        if (!success) return;
        if (!identity.equals(token)) {
            identity=token;
            initialized=false;
            previous=null;
        }
        if (value==null) return;
        if (initialized&&!value.equals(previous)&&!MainActivity.ownsClipboardFocus()
                &&getSystemService(PowerManager.class).isInteractive()) {
            try {
                getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("RemotePC",value));
                lastReceived=value;
            }catch(SecurityException ignored){}
        }
        previous=value;
        initialized=true;
    }

    private void disconnect() {
        LanWire wire=connection;
        connection=null;
        if(wire!=null)wire.close();
    }

    @Override public void onDestroy() {
        ended=true;
        lastReceived=null;
        timer.removeCallbacksAndMessages(null);
        disconnect();
        worker.shutdownNow();
        stopForeground(STOP_FOREGROUND_REMOVE);
        super.onDestroy();
    }
}
