package pl.remotepc.mobile

import android.content.SharedPreferences
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import java.io.IOException
import java.io.InputStream
import java.io.InterruptedIOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.util.Locale
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import org.json.JSONException
import org.json.JSONObject

internal class LiveLink(private val host: MainActivity) {
    private val devices = SavedDevices(host)
    @Volatile private var prefs = devices.prefs(devices.active())
    private val timer = Handler(Looper.getMainLooper())
    private val queue = Executors.newSingleThreadExecutor()
    private val files = Executors.newSingleThreadExecutor()
    private val wakeWorker = Executors.newSingleThreadScheduledExecutor()
    private val polling = AtomicBoolean()
    private val moving = AtomicBoolean()
    private val refreshingTasks = AtomicBoolean()
    private val transfer = AtomicBoolean()
    private val pairing = AtomicBoolean()
    private val syncBusy = AtomicBoolean()
    @Volatile private var closed = false
    @Volatile private var visible = false
    @Volatile private var online = false
    @Volatile private var switching = false
    @Volatile private var generation = 0
    @Volatile private var wire: LanWire? = null
    @Volatile private var fileWire: LanWire? = null
    @Volatile private var cancelled = false
    @Volatile private var features = prefs.getInt("features", 0)
    @Volatile private var fileLimit = prefs.getLong("limit", LEGACY_LIMIT)
    @Volatile private var wakeUntil = 0L

    private val tick = object : Runnable {
        override fun run() {
            if (visible && !closed) {
                poll()
                timer.postDelayed(this, 5500)
            }
        }
    }

    fun paired(): Boolean = prefs.contains("token")
    fun usable(): Boolean = paired() && online && !switching
    fun server(): Boolean = get("role") == "server"
    private fun port(): Int = prefs.getInt("port", LanWire.PORT)
    private fun get(key: String): String = prefs.string(key)

    fun active(yes: Boolean) {
        visible = yes
        timer.removeCallbacks(tick)
        if (yes && !closed) timer.post(tick)
        else if (!closed) queue.execute { if (!visible) reset() }
    }

    fun close() {
        closed = true
        generation++
        timer.removeCallbacksAndMessages(null)
        queue.shutdown()
        wakeWorker.shutdownNow()
        cancelFile()
        files.shutdownNow()
        wire?.close()
    }

    private fun reset() {
        wire?.close()
        wire = null
    }

    fun emit(event: String, data: JSONObject) = host.event(event, data)

    fun state() {
        val settings = host.getPreferences(0)
        val state = JSONObject()
            .put("version", BuildConfig.VERSION_NAME)
            .put("paired", paired()).put("online", online && paired())
            .put("name", get("name")).put("sync", settings.getBoolean("liveSync", false))
            .put("id", devices.active()).put("address", get("ip"))
            .put("role", if (server()) "server" else "pc").put("devices", devices.list())
            .put("features", features).put("limit", fileLimit).put("wake", get("wakeMac").isNotEmpty())
            .put("waking", wakeUntil > SystemClock.elapsedRealtime())
            .put("background", settings.getBoolean(ClipboardPeer.BACKGROUND, false))
        emit("state", state)
    }

    private fun report(error: Exception) {
        if (!closed) emit("error", `object`("message", error.message ?: "Brak odpowiedzi z PC."))
    }

    @JvmOverloads
    fun pair(raw: String, hint: String, role: String = "pc") {
        if (role != "pc") return
        val code = raw.replace("-", "").replace(" ", "").uppercase(Locale.ROOT)
        if (switching || !PAIR_CODE.matches(code) || !pairing.compareAndSet(false, true)) {
            emit("pairError", `object`("message", "Sprawdź szesnaście znaków kodu z PC."))
            return
        }
        val current = generation
        queue.execute {
            try {
                val expected = "pc"
                val (address, port) = pairAddress(hint)
                val peer = LanWire.discover(code, "", address, port)
                val token = LanWire.random(32)
                val request = `object`("op", "pair").put("code", code).put("token", token)
                    .put("device", Build.MODEL).put("role", expected)
                reset()
                LanWire(peer.ip, peer.pin, port, 1800, 7000).use { connection ->
                    if (closed || current != generation) return@execute
                    val saved = devices.pending.edit()
                        .putString("pendingIp", peer.ip).putString("pendingPin", peer.pin)
                        .putString("pendingToken", token).putString("role", expected).putInt("port", port)
                        .putLong("expires", System.currentTimeMillis() + 90_000).commit()
                    if (!saved) throw IOException("Nie udało się zapisać parowania.")
                    connection.send(request)
                    val result = connection.reply()
                    if (closed || current != generation) return@execute
                    if (expected != peerRole(result)) {
                        devices.pending.edit().clear().apply()
                        throw IOException("Odpowiedziało urządzenie innego typu. Sprawdź adres i port.")
                    }
                    commitPeer(peer.ip, peer.pin, token, result, port)
                }
            } catch (error: Exception) {
                if (!closed && current == generation) emit("pairError", `object`("message", error.message))
            } finally {
                pairing.set(false)
            }
        }
    }

    private fun pairAddress(hint: String): Pair<String, Int> {
        val address = hint.trim()
        if (':' !in address) return address to LanWire.PORT
        val parts = address.split(':')
        if (parts.size != 2 || !PORT_PATTERN.matches(parts[1])) {
            throw IOException("Podaj adres IPv4 lub IPv4:port.")
        }
        val port = parts[1].toInt()
        if (port !in 1024..65535) throw IOException("Port musi być w zakresie 1024–65535.")
        return parts[0] to port
    }

    private fun commitPeer(ip: String, pin: String, token: String, result: JSONObject, port: Int) {
        val id = devices.save(ip, pin, token, result.optString("name"), peerRole(result), port)
        generation++
        wakeUntil = 0
        cancelFile()
        reset()
        prefs = devices.prefs(id)
        capabilities(result)
        online = true
        state()
        emit("paired", JSONObject())
    }

    fun select(id: String) {
        if (!devices.contains(id) || id == devices.active()) return
        switchDevice { devices.select(id) }
    }

    fun forget() {
        val id = devices.active()
        if (id.isEmpty()) return
        switchDevice { devices.forget(id) }
    }

    private fun switchDevice(select: () -> Unit) {
        if (switching || pairing.get()) return
        switching = true
        generation++
        wakeUntil = 0
        cancelFile()
        online = false
        queue.execute {
            try {
                if (closed) return@execute
                reset()
                select()
                prefs = devices.prefs(devices.active())
                features = prefs.getInt("features", 0)
                fileLimit = prefs.getLong("limit", LEGACY_LIMIT)
            } finally {
                switching = false
                if (!closed) {
                    state()
                    timer.post(::poll)
                }
            }
        }
    }

    private fun recoverPair(current: Int) {
        val pending = devices.pending
        if (!pending.contains("pendingToken")) return
        val now = System.currentTimeMillis()
        if (now > pending.getLong("expires", now + 1000)) {
            pending.edit().clear().apply()
            return
        }
        val ip = pending.string("pendingIp")
        val pin = pending.string("pendingPin")
        val token = pending.string("pendingToken")
        val port = pending.getInt("port", LanWire.PORT)
        try {
            LanWire(ip, pin, port, 600, 1300).use { connection ->
                connection.send(`object`("op", "status").put("token", token))
                val result = connection.reply()
                if (closed || current != generation || switching) return
                if (pending.getString("role", "pc") == peerRole(result)) {
                    commitPeer(ip, pin, token, result, port)
                } else {
                    pending.edit().clear().apply()
                }
            }
        } catch (_: Exception) {
            // The token stays pending until the next polling attempt or expiry.
        }
    }

    private fun command(request: JSONObject, statusOnly: Boolean = false): JSONObject {
        if (!paired() || closed) throw IOException("Najpierw sparuj komputer.")
        val connection = wire ?: LanWire(get("ip"), get("pin"), port(),
            if (statusOnly) 1000 else 1800, if (statusOnly) 2500 else 7000).also { wire = it }
        connection.socket.soTimeout = if (statusOnly) 2500 else 7000
        connection.send(request.put("token", get("token")))
        return connection.reply()
    }

    // Only status is safe to retry automatically. Never replay a mouse click, upload or shutdown.
    private fun refreshStatus(current: Int) {
        val existing = wire != null
        try {
            applyStatus(command(`object`("op", "status"), true))
            return
        } catch (_: Exception) {
            reset()
        }
        if (closed || current != generation || switching) return
        if (existing) {
            try {
                applyStatus(command(`object`("op", "status"), true))
                return
            } catch (_: Exception) {
                reset()
            }
        }
        val peer = LanWire.discover("", get("pin"), get("ip"), port())
        if (closed || current != generation || switching) return
        prefs.edit().putString("ip", peer.ip).apply()
        applyStatus(command(`object`("op", "status"), true))
    }

    private fun poll() {
        if (closed || switching || host.locked() || wakeUntil > SystemClock.elapsedRealtime() ||
            (!paired() && !devices.pending.contains("pendingToken")) || !polling.compareAndSet(false, true)
        ) return
        val current = generation
        queue.execute {
            try {
                if (closed || switching || current != generation) return@execute
                recoverPair(current)
                if (!paired() || current != generation) return@execute
                refreshStatus(current)
                if (current == generation && !switching && !closed) online = true
            } catch (_: Exception) {
                if (current == generation) online = false
                reset()
            } finally {
                polling.set(false)
                if (closed) reset() else if (current == generation) state()
            }
        }
    }

    private fun applyStatus(result: JSONObject) {
        if (peerRole(result) != if (server()) "server" else "pc") {
            throw IOException("Odpowiedziało urządzenie innego typu.")
        }
        capabilities(result)
    }

    private fun capabilities(result: JSONObject) {
        features = result.optInt("features")
        fileLimit = minOf(LanWire.MAX_FILE, result.optLong("limit", LEGACY_LIMIT))
        if (prefs.getInt("features", -1) != features || prefs.getLong("limit", -1L) != fileLimit) {
            prefs.edit().putInt("features", features).putLong("limit", fileLimit).apply()
        }
        val target = result.optJSONObject("wake") ?: return
        val mac = target.optString("mac")
        val broadcast = target.optString("broadcast")
        if (MAC_ADDRESS.matches(mac) && BROADCAST.matches(broadcast) &&
            (get("wakeMac") != mac || get("wakeBroadcast") != broadcast)
        ) {
            prefs.edit().putString("wakeMac", mac).putString("wakeBroadcast", broadcast).apply()
        }
    }

    fun wake() {
        val mac = get("wakeMac")
        val broadcast = get("wakeBroadcast")
        if (!paired() || server() || mac.isEmpty()) {
            emit("error", `object`("message", "Podłącz PC przez Ethernet i skonfiguruj Wake-on-LAN w aplikacji na Fedorze."))
            return
        }
        val now = SystemClock.elapsedRealtime()
        if (wakeUntil > now) return
        wakeUntil = now + 35_000
        val current = generation
        state()
        wakeWorker.execute {
            if (closed || current != generation) return@execute
            try {
                DatagramSocket().use { udp ->
                    val packet = ByteArray(102)
                    val parts = mac.split(':').map { it.toInt(16).toByte() }
                    for (index in packet.indices) {
                        packet[index] = if (index < 6) 255.toByte() else parts[(index - 6) % 6]
                    }
                    val destinations = linkedSetOf<InetAddress>()
                    val known = InetAddress.getByName(broadcast)
                    if (LanWire.local(known)) destinations.add(known)
                    destinations.add(InetAddress.getByName("255.255.255.255"))
                    udp.broadcast = true
                    var sent = false
                    repeat(3) { attempt ->
                        if (closed || current != generation) return@execute
                        for (address in destinations) {
                            try {
                                udp.send(DatagramPacket(packet, packet.size, address, 9))
                                sent = true
                            } catch (_: IOException) {
                                // Continue with the remaining addresses.
                            }
                        }
                        if (attempt < 2) Thread.sleep(150)
                    }
                    if (!sent) throw IOException("Nie udało się wysłać pakietu Wake-on-LAN.")
                }
                emit("wakeSent", JSONObject())
                wakeCheck(current, 0)
            } catch (error: Exception) {
                if (!closed && current == generation) {
                    wakeUntil = 0
                    state()
                    report(error)
                }
            }
        }
    }

    private fun wakeCheck(current: Int, attempt: Int) {
        if (closed || current != generation) return
        if (SystemClock.elapsedRealtime() >= wakeUntil) {
            wakeUntil = 0
            state()
            return
        }
        try {
            val target = prefs
            val savedIp = target.string("ip")
            val pin = target.string("pin")
            val token = target.string("token")
            val port = target.getInt("port", LanWire.PORT)
            val ip = if (attempt > 0 && attempt % 5 == 0) LanWire.discover("", pin, savedIp, port).ip else savedIp
            if (closed || current != generation) return
            val result = LanWire(ip, pin, port, 450, 1000).use { probe ->
                probe.send(`object`("op", "status").put("token", token))
                probe.reply()
            }
            if (closed || current != generation) return
            queue.execute {
                if (closed || current != generation) return@execute
                reset()
                prefs.edit().putString("ip", ip).apply()
                capabilities(result)
                online = true
                wakeUntil = 0
                state()
            }
        } catch (_: Exception) {
            if (!closed) wakeWorker.schedule({ wakeCheck(current, attempt + 1) }, 650, TimeUnit.MILLISECONDS)
        }
    }

    fun syncClipboard(local: String?, previous: String?) {
        if (server() || !usable() || !syncBusy.compareAndSet(false, true)) return
        val current = generation
        queue.execute {
            try {
                if (closed || current != generation || !visible || host.locked()) return@execute
                if (local != null && local != previous) {
                    command(`object`("op", "clipSet").put("text", local))
                    if (current == generation) host.clipboardSent(local)
                } else {
                    val result = command(`object`("op", "clipWatch").put("previous", JSONObject.wrap(previous)))
                    if (current == generation && result.has("text")) {
                        host.applySyncedClipboard(local, result.getString("text"))
                    }
                }
            } catch (_: Exception) {
                reset()
            } finally {
                syncBusy.set(false)
            }
        }
    }

    fun action(op: String, payload: String) {
        if (server()) return
        if (!usable()) {
            emit("error", `object`("message", "Komputer jest offline."))
            return
        }
        val motion = op == "move"
        val taskRefresh = op == "tasks" || op == "apps"
        if (motion && !moving.compareAndSet(false, true)) return
        if (taskRefresh && !refreshingTasks.compareAndSet(false, true)) return
        val current = generation
        queue.execute {
            try {
                if (closed || current != generation || !visible || host.locked()) return@execute
                val args = JSONObject(payload)
                val result = command(args.put("op", op))
                if (current != generation || closed) return@execute
                if (op == "clipGet" || (op == "clipWatch" && result.has("text"))) {
                    host.setClipboard(result.optString("text"))
                }
                if (!motion && op != "clipWatch") emit(op, result.put("deviceId", devices.active()))
            } catch (error: Exception) {
                reset()
                if (current != generation || closed || op == "clipWatch") return@execute
                if (motion) {
                    host.motionError(error.message)
                } else {
                    report(error)
                }
            } finally {
                if (motion) moving.set(false)
                if (taskRefresh) refreshingTasks.set(false)
            }
        }
    }

    fun cancelFile() {
        cancelled = true
        fileWire?.close()
    }

    private fun contentSize(uri: Uri): Long {
        return try {
            host.contentResolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null).use { rows ->
                if (rows != null && rows.moveToFirst() && !rows.isNull(0)) rows.getLong(0) else -1
            }
        } catch (_: RuntimeException) {
            -1L
        }
    }

    private fun cleanNew(uri: Uri, created: Boolean) {
        if (created) runCatching { DocumentsContract.deleteDocument(host.contentResolver, uri) }
    }

    fun file(uri: Uri, name: String, upload: Boolean, created: Boolean) {
        if (server() || !usable() || !transfer.compareAndSet(false, true)) {
            cleanNew(uri, created)
            emit("error", `object`("message", "Brak połączenia lub trwa inny transfer."))
            return
        }
        cancelled = false
        val current = generation
        val deviceId = devices.active()
        val target = prefs
        val targetPort = target.getInt("port", LanWire.PORT)
        val streaming = features >= 3
        val limit = fileLimit
        val token = target.string("token")
        val ip = target.string("ip")
        val pin = target.string("pin")
        fileEvent("fileStart", deviceId, `object`("name", name))
        files.execute {
            var complete = false
            try {
                if (closed || current != generation || host.locked() || cancelled) return@execute
                LanWire(ip, pin, targetPort, 1800, 7000).use { connection ->
                    fileWire = connection
                    connection.socket.soTimeout = 45_000
                    if (cancelled || current != generation) return@execute
                    val op = if (!upload) "get" else if (streaming) "putStream" else "put"
                    val request = `object`("op", op).put("token", token).put("name", name)
                    if (upload) {
                        sendFile(connection, request, uri, streaming, limit, deviceId)
                    } else {
                        receiveFile(connection, request, uri, name, deviceId)
                    }
                    complete = true
                }
            } catch (error: Exception) {
                if (!cancelled && current == generation) fileEvent("error", deviceId, `object`("message", error.message))
            } finally {
                fileWire = null
                if (!complete) cleanNew(uri, created)
                fileEvent("fileEnd", deviceId, `object`("cancelled", cancelled))
                transfer.set(false)
            }
        }
    }

    private fun sendFile(
        wire: LanWire, request: JSONObject, uri: Uri, streaming: Boolean, limit: Long, deviceId: String,
    ) {
        val size = contentSize(uri)
        if (size > limit) throw IOException("Plik przekracza limit tego komputera.")
        if (!streaming && size < 0) {
            throw IOException("Zaktualizuj aplikację PC, aby przesłać plik o nieznanym rozmiarze.")
        }
        if (!streaming) request.put("size", size)
        wire.send(request)
        host.contentResolver.openInputStream(uri).use { input ->
            if (input == null) throw IOException("Brak dostępu do pliku.")
            val progress = progress(size, deviceId)
            if (streaming) uploadStream(wire, input, size, limit, progress) else LanWire.copy(input, wire.out, size, progress)
        }
        fileEvent("fileDone", deviceId, `object`("name", wire.reply().getString("name")).put("dir", "send"))
    }

    private fun receiveFile(wire: LanWire, request: JSONObject, uri: Uri, name: String, deviceId: String) {
        wire.send(request)
        val size = wire.reply().getLong("size")
        if (size < 0 || size > LanWire.MAX_FILE) throw IOException("Plik przekracza maksymalny rozmiar 5 GB.")
        host.contentResolver.openOutputStream(uri, "wt").use { output ->
            if (output == null) throw IOException("Nie można zapisać pliku.")
            LanWire.copy(wire.`in`, output, size, progress(size, deviceId))
        }
        fileEvent("fileDone", deviceId, `object`("name", name).put("dir", "receive"))
    }

    private fun fileEvent(event: String, deviceId: String, data: JSONObject) {
        emit(event, data.put("deviceId", deviceId))
    }

    private fun progress(total: Long, deviceId: String): LanWire.Progress {
        var last = 0L
        return LanWire.Progress { bytes ->
            val now = SystemClock.elapsedRealtime()
            if (now - last >= 400) {
                last = now
                fileEvent("fileProgress", deviceId, `object`("bytes", bytes).put("total", total))
            }
        }
    }

    private fun uploadStream(
        wire: LanWire, input: InputStream, size: Long, limit: Long, progress: LanWire.Progress,
    ) {
        val buffer = ByteArray(65_536)
        var transferred = 0L
        while (true) {
            val count = input.read(buffer)
            if (count < 0) break
            if (cancelled) throw InterruptedIOException()
            if (count == 0) continue
            transferred += count
            if (transferred > limit) throw IOException("Plik przekracza maksymalny rozmiar 5 GB.")
            wire.out.writeInt(count)
            wire.out.write(buffer, 0, count)
            progress.update(transferred)
        }
        if (size >= 0 && transferred != size) throw IOException("Rozmiar pliku zmienił się podczas odczytu.")
        wire.out.writeInt(0)
        wire.out.flush()
    }

    companion object {
        private const val LEGACY_LIMIT = 32L * 1024 * 1024
        private val PAIR_CODE = Regex("[A-HJ-NP-Z2-9]{16}")
        private val PORT_PATTERN = Regex("[0-9]{1,5}")
        private val MAC_ADDRESS = Regex("(?i)[0-9a-f]{2}(:[0-9a-f]{2}){5}")
        private val BROADCAST = Regex("[0-9.]{7,15}")

        @JvmStatic
        fun `object`(key: String, value: Any?): JSONObject = JSONObject().apply {
            try {
                put(key, value)
            } catch (_: JSONException) {
                // Older Android implementations reject non-finite numeric values.
            }
        }

        private fun peerRole(result: JSONObject): String = result.optString("role", "pc")

        private fun SharedPreferences.string(key: String): String = getString(key, "").orEmpty()
    }
}
