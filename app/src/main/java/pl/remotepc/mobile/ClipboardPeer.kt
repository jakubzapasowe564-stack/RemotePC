package pl.remotepc.mobile

import android.content.Context
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.os.Build
import java.io.IOException
import org.json.JSONObject

internal class ClipboardPeer(context: Context) {
    private val devices = SavedDevices(context)
    val settings: SharedPreferences = context.getSharedPreferences("MainActivity", Context.MODE_PRIVATE)
    private val release = context.getSharedPreferences("release", Context.MODE_PRIVATE)
    private val version = try {
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        @Suppress("DEPRECATION")
        if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else info.versionCode.toLong()
    } catch (_: PackageManager.NameNotFoundException) {
        0L
    }

    private fun pairing() = devices.desktop()
    fun name(): String = pairing().getString("name", "sparowany komputer").orEmpty()
    fun allowed(): Boolean = pairing().contains("token") && release.getLong("code", 0) <= version
    fun background(): Boolean = allowed() && settings.getBoolean(BACKGROUND, false)
    fun token(): String = pairing().getString("token", "").orEmpty()
    private fun ip(): String = pairing().getString("ip", "").orEmpty()
    private fun pin(): String = pairing().getString("pin", "").orEmpty()

    fun connect(rediscover: Boolean): LanWire {
        val peer = pairing()
        val initial = peer.getString("ip", "").orEmpty()
        val pin = peer.getString("pin", "").orEmpty()
        val token = peer.getString("token", "").orEmpty()
        val port = peer.getInt("port", LanWire.PORT)
        val address = if (rediscover) LanWire.discover("", pin, initial, port).ip else initial
        val wire = LanWire(address, pin, port, 1000, 3500)
        if (initial != address && initial == ip() && token == token() && pin == pin()) {
            peer.edit().putString("ip", address).apply()
        }
        return wire
    }

    fun exchange(wire: LanWire, token: String, op: String, field: String, value: String?): JSONObject {
        if (!allowed() || token != token()) throw IOException("Brak aktualnego parowania z komputerem.")
        val request = JSONObject().put("op", op).put("token", token).put(field, JSONObject.wrap(value))
        wire.send(request)
        return wire.reply()
    }

    companion object {
        const val BACKGROUND = "backgroundClipboard"
    }
}
