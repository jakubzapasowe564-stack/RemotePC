package pl.remotepc.mobile;

import android.content.Context;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.os.Build;
import org.json.JSONObject;

final class ClipboardPeer {
    static final String SETTINGS = "MainActivity";
    static final String BACKGROUND = "backgroundClipboard";
    private final SavedDevices devices;
    final SharedPreferences settings;
    private final SharedPreferences release;
    private final long version;

    ClipboardPeer(Context context) {
        devices = new SavedDevices(context);
        settings = context.getSharedPreferences(SETTINGS, Context.MODE_PRIVATE);
        release = context.getSharedPreferences("release", Context.MODE_PRIVATE);
        long installed = 0;
        try {
            android.content.pm.PackageInfo info = context.getPackageManager().getPackageInfo(context.getPackageName(), 0);
            installed = Build.VERSION.SDK_INT >= 28 ? info.getLongVersionCode() : info.versionCode;
        } catch (PackageManager.NameNotFoundException ignored) {}
        version = installed;
    }

    private SharedPreferences pairing(){return devices.desktop();}
    String name(){return pairing().getString("name","sparowany komputer");}
    boolean allowed() { return pairing().contains("token") && release.getLong("code",0)<=version; }
    boolean background() { return allowed() && settings.getBoolean(BACKGROUND,false); }
    String token() { return pairing().getString("token",""); }
    String ip() { return pairing().getString("ip",""); }
    String pin() { return pairing().getString("pin",""); }

    LanWire connect(boolean rediscover) throws Exception {
        SharedPreferences peer=pairing();
        String initial=peer.getString("ip",""), pin=peer.getString("pin",""), token=peer.getString("token","");
        int port=peer.getInt("port",LanWire.PORT);
        String address = rediscover ? LanWire.discover("",pin,initial,port).ip : initial;
        LanWire wire = new LanWire(address,pin,port,1000,3500);
        if (!initial.equals(address) && initial.equals(ip()) && token.equals(token()) && pin.equals(pin()))
            peer.edit().putString("ip",address).apply();
        return wire;
    }

    JSONObject exchange(LanWire wire, String token, String op, String field, String value) throws Exception {
        if (!allowed() || !token.equals(token())) throw new java.io.IOException("Brak aktualnego parowania z komputerem.");
        JSONObject request = LiveLink.object("op",op).put("token",token).put(field,JSONObject.wrap(value));
        wire.send(request);
        return wire.reply();
    }
}
