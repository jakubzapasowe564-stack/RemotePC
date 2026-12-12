package pl.remotepc.mobile

import android.content.Context
import android.content.SharedPreferences
import java.io.IOException
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** Preserves saved identities and imports the single-device storage used by older releases. */
internal class SavedDevices(context: Context) {
    private val context = context.applicationContext

    @JvmField
    val catalog: SharedPreferences = this.context.getSharedPreferences("device-list", Context.MODE_PRIVATE)

    @JvmField
    val pending: SharedPreferences = this.context.getSharedPreferences("device-pending", Context.MODE_PRIVATE)

    init {
        synchronized(lock) {
            if (!catalog.getBoolean("migrated", false)) migrate()
            if (pending.getString("role", "pc") != "pc") pending.edit().clear().apply()
        }
    }

    private fun migrate() {
        val old = context.getSharedPreferences("trusted-pc", Context.MODE_PRIVATE)
        val edit = catalog.edit().putBoolean("migrated", true)
        if (old.contains("token")) {
            val target = prefs("legacy").edit().putString("role", "pc")
            for (key in listOf("ip", "pin", "token", "name", "wakeMac", "wakeBroadcast")) {
                if (old.contains(key)) target.putString(key, old.getString(key, ""))
            }
            if (!target.commit()) return
            edit.putString("ids", JSONArray().put("legacy").toString())
                .putString("active", "legacy")
                .putString("desktop", "legacy")
        } else if (old.contains("pendingToken")) {
            val request = pending.edit().putInt("port", LanWire.PORT).putString("role", "pc")
            for (key in listOf("pendingIp", "pendingPin", "pendingToken")) {
                request.putString(key, old.getString(key, ""))
            }
            if (!request.commit()) return
        }
        if (edit.commit()) old.edit().clear().apply()
    }

    fun active(): String {
        val selected = catalog.getString("active", "").orEmpty()
        return selected.takeIf { it in ids() } ?: ids().firstOrNull().orEmpty()
    }
    fun desktop(): SharedPreferences = prefs(catalog.getString("desktop", "").orEmpty())
    fun prefs(id: String): SharedPreferences =
        context.getSharedPreferences("trusted-device-$id", Context.MODE_PRIVATE)

    fun ids(): List<String> {
        val ids = mutableListOf<String>()
        try {
            val entries = JSONArray(catalog.getString("ids", "[]"))
            for (index in 0 until entries.length()) {
                val id = entries.getString(index)
                if (prefs(id).getString("role", "pc") == "pc") ids.add(id)
            }
        } catch (_: JSONException) {
            // Keep the readable entries of an older or partially written catalog.
        }
        return ids
    }

    fun contains(id: String): Boolean = id in ids()

    fun byPin(pin: String): String =
        ids().firstOrNull { prefs(it).getString("pin", "") == pin }.orEmpty()

    fun save(ip: String, pin: String, token: String, name: String, role: String, port: Int): String =
        synchronized(lock) {
            val ids = ids().toMutableList()
            val id = byPin(pin).ifEmpty { LanWire.random(8).also { ids.add(it) } }
            val saved = prefs(id).edit().putString("ip", ip).putString("pin", pin).putString("token", token)
                .putString("name", name).putString("role", role).putInt("port", port).commit()
            if (!saved) throw IOException("Nie udało się zapisać parowania.")
            val edit = catalog.edit().putString("ids", JSONArray(ids).toString()).putString("active", id)
            if (role == "pc") edit.putString("desktop", id)
            if (!edit.commit()) throw IOException("Nie udało się zapisać listy urządzeń.")
            pending.edit().clear().apply()
            id
        }

    fun select(id: String) {
        synchronized(lock) {
            if (!contains(id)) return
            val edit = catalog.edit().putString("active", id)
            if (prefs(id).getString("role", "pc") == "pc") edit.putString("desktop", id)
            edit.commit()
        }
    }

    fun forget(id: String) {
        synchronized(lock) {
            val ids = ids().toMutableList()
            if (!ids.remove(id)) return
            val edit = catalog.edit().putString("ids", JSONArray(ids).toString())
            if (catalog.getString("desktop", "") == id) {
                val fallback = ids.firstOrNull { prefs(it).getString("role", "pc") == "pc" }.orEmpty()
                edit.putString("desktop", fallback)
            }
            if (active() == id) edit.putString("active", ids.firstOrNull().orEmpty())
            if (edit.commit()) prefs(id).edit().clear().apply()
        }
    }

    fun list(): JSONArray = JSONArray().apply {
        for (id in ids()) {
            val entry = prefs(id)
            try {
                put(
                    JSONObject()
                        .put("id", id)
                        .put("name", entry.getString("name", ""))
                        .put("ip", entry.getString("ip", ""))
                        .put("port", entry.getInt("port", LanWire.PORT))
                        .put("role", entry.getString("role", "pc")),
                )
            } catch (_: JSONException) {
                // A malformed entry does not hide the rest of the catalog.
            }
        }
    }

    private companion object {
        val lock = Any()
    }
}
