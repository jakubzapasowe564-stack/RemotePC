package pl.remotepc.mobile

import android.content.Context
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.os.Build
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.InterruptedIOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.Locale
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import org.json.JSONException
import org.json.JSONObject

internal class Updater(private val host: MainActivity) {
    private val prefs = host.getSharedPreferences("release", Context.MODE_PRIVATE)
    private val credential = GitHubCredential(host)
    private val installed = try {
        code(host.packageManager.getPackageInfo(host.packageName, 0))
    } catch (error: PackageManager.NameNotFoundException) {
        throw IllegalStateException(error)
    }
    private val io = Executors.newSingleThreadExecutor()
    private val checking = AtomicBoolean()

    @Volatile
    private var closed = false

    init {
        if (!required()) prefs.edit().clear().apply()
    }

    fun required(): Boolean = prefs.getLong("code", 0) > installed

    fun versionLabel(): String {
        val versionCode = prefs.getLong("code", 0).toString()
        return prefs.getString("name", versionCode) ?: versionCode
    }

    fun close() {
        closed = true
        io.shutdownNow()
    }

    private fun post(action: () -> Unit) {
        if (closed) return
        host.runOnUiThread {
            if (!closed && !host.isDestroyed) action()
        }
    }

    private fun connect(path: String, metadata: Boolean, token: String): HttpURLConnection {
        var url = URL(ReleaseConfig.BASE + path)
        for (hop in 0 until 6) {
            val domain = url.host.lowercase(Locale.ROOT)
            if (url.protocol != "https" || url.userInfo != null || url.port !in setOf(-1, 443) ||
                (hop > 0 && domain !in DOWNLOAD_HOSTS)
            ) {
                throw IOException("Adres poza kanałem aktualizacji GitHub.")
            }
            val connection = url.openConnection() as HttpURLConnection
            connection.connectTimeout = if (metadata) 3500 else 7000
            connection.readTimeout = if (metadata) 4500 else 18_000
            connection.useCaches = false
            connection.instanceFollowRedirects = false
            connection.setRequestProperty("Cache-Control", "no-cache")
            if (hop == 0) {
                connection.setRequestProperty("Authorization", "Bearer $token")
                connection.setRequestProperty(
                    "Accept", if (metadata) "application/vnd.github+json" else "application/octet-stream",
                )
            }
            val status = try {
                connection.responseCode
            } catch (error: IOException) {
                connection.disconnect()
                throw error
            }
            if (status == HttpURLConnection.HTTP_OK) return connection
            try {
                val next = connection.getHeaderField("Location")
                if (status !in REDIRECTS || next == null) throw IOException("HTTP $status")
                url = URL(url, next)
            } finally {
                connection.disconnect()
            }
        }
        throw IOException("Zbyt wiele przekierowań GitHub.")
    }

    private fun readJson(path: String, metadata: Boolean, token: String, limit: Int): JSONObject {
        val connection = connect(path, metadata, token)
        try {
            return connection.inputStream.use { input ->
                val output = ByteArrayOutputStream()
                val buffer = ByteArray(2048)
                while (true) {
                    val size = input.read(buffer)
                    if (size == -1) break
                    if (output.size() + size > limit) throw IOException("Odpowiedź GitHub jest za duża.")
                    output.write(buffer, 0, size)
                }
                JSONObject(output.toByteArray().toString(Charsets.UTF_8))
            }
        } finally {
            connection.disconnect()
        }
    }

    fun setToken(token: String) {
        io.execute {
            try {
                credential.save(token)
                post {
                    val message = if (token.isEmpty()) {
                        "Usunięto dostęp do GitHuba."
                    } else {
                        "Zapisano dostęp do GitHuba. Sprawdzam wydanie."
                    }
                    host.githubAccessResult(message)
                }
                check(report = true)
            } catch (_: Exception) {
                post { host.githubAccessResult("Nie udało się zapisać dostępu do GitHuba.") }
            }
        }
    }

    fun check() = check(report = false)

    private fun check(report: Boolean) {
        if (closed || ReleaseConfig.BASE.isEmpty() || !checking.compareAndSet(false, true)) return
        io.execute {
            try {
                val token = credential.read()
                if (token.isEmpty()) return@execute
                val release = readJson("/releases/latest", true, token, 256 * 1024)
                val manifest = asset(release, MANIFEST).getLong("id")
                val row = readJson("/releases/assets/$manifest", false, token, 16_384)
                val next = row.getLong("version_code")
                val name = row.getString("version_name")
                val tag = row.getString("tag")
                val path = row.getString("apk_path")
                val hash = row.getString("sha256")
                val size = row.optLong("size_bytes", 0)
                if (!releaseMatches(tag, name, path, hash, size) || tag != release.getString("tag_name")) {
                    throw JSONException("Niespójne wydanie GitHub.")
                }
                val apk = asset(release, path)
                if (apk.getLong("size") != size) throw JSONException("Niezgodny rozmiar APK.")
                if (next <= installed) {
                    if (report) post { host.githubAccessResult("Połączono z GitHubem. Masz aktualną wersję.") }
                    return@execute
                }
                if (!closed && next >= prefs.getLong("code", 0)) {
                    prefs.edit().putLong("code", next).putLong("asset", apk.getLong("id"))
                        .putString("name", name).putString("tag", tag).putString("path", path)
                        .putString("hash", hash).putLong("size", size).commit()
                }
            } catch (error: Exception) {
                if (error !is IOException && error !is JSONException) throw error
                if (report) post { host.githubAccessResult("GitHub odrzucił dostęp lub nie ma poprawnego wydania.") }
            } finally {
                checking.set(false)
                post(host::finishCheck)
            }
        }
    }

    @Suppress("DEPRECATION")
    private fun verify(file: File, size: Long, hash: String, next: Long) {
        if (file.length() != size || digest(file) != hash) throw SecurityException()
        val manager = host.packageManager
        val archive = manager.getPackageArchiveInfo(file.path, PackageManager.GET_SIGNATURES)
        val current = manager.getPackageInfo(host.packageName, PackageManager.GET_SIGNATURES)
        if (archive == null || archive.packageName != host.packageName || code(archive) != next ||
            archive.signatures.isNullOrEmpty() || !archive.signatures.contentEquals(current.signatures)
        ) {
            throw SecurityException()
        }
    }

    fun download() {
        io.execute {
            var temporary: File? = null
            try {
                val next = prefs.getLong("code", 0)
                val size = prefs.getLong("size", 0)
                val path = prefs.getString("path", "").orEmpty()
                val hash = prefs.getString("hash", "").orEmpty()
                val tag = prefs.getString("tag", "").orEmpty()
                val name = prefs.getString("name", "").orEmpty()
                val assetId = prefs.getLong("asset", 0)
                if (assetId <= 0 || next <= installed || !releaseMatches(tag, name, path, hash, size)) {
                    throw SecurityException()
                }
                val target = UpdateFile.file(host)
                if (target.isFile && target.length() == size && digest(target) == hash) {
                    verify(target, size, hash, next)
                    post(host::launchInstaller)
                    return@execute
                }
                val token = credential.read()
                if (token.isEmpty()) {
                    post { host.message("Ustaw dostęp do prywatnego repozytorium GitHub.") }
                    return@execute
                }
                val incoming = File.createTempFile("remotepc-", ".apk", host.cacheDir)
                temporary = incoming
                downloadAsset(assetId, token, size, incoming)
                verify(incoming, size, hash, next)
                if (closed) return@execute
                if (!incoming.renameTo(target)) throw IOException("Nie udało się zapisać APK.")
                post(host::launchInstaller)
            } catch (_: SecurityException) {
                post { host.message("Weryfikacja pakietu nie powiodła się. Sprawdź aktualizację ponownie.") }
            } catch (_: Exception) {
                post { host.message("Nie udało się przygotować aktualizacji. Sprawdź połączenie i spróbuj ponownie.") }
            } finally {
                temporary?.delete()
            }
        }
    }

    private fun downloadAsset(assetId: Long, token: String, size: Long, target: File) {
        val connection = connect("/releases/assets/$assetId", false, token)
        try {
            connection.inputStream.use { input ->
                target.outputStream().use { output ->
                    val buffer = ByteArray(32_768)
                    var total = 0L
                    var last = -1
                    while (true) {
                        val count = input.read(buffer)
                        if (count == -1) break
                        if (closed || Thread.currentThread().isInterrupted) throw InterruptedIOException()
                        total += count
                        if (total > size) throw SecurityException()
                        output.write(buffer, 0, count)
                        val percent = (100 * total / size).toInt()
                        if (percent != last) {
                            last = percent
                            post { host.bytes(percent) }
                        }
                    }
                    output.fd.sync()
                }
            }
        } finally {
            connection.disconnect()
        }
    }

    companion object {
        private const val MANIFEST = "remotepc-release.json"
        private const val MAX_BYTES = 100L * 1024 * 1024
        private val DOWNLOAD_HOSTS = setOf("release-assets.githubusercontent.com", "objects.githubusercontent.com")
        private val REDIRECTS = setOf(301, 302, 303, 307, 308)
        private val VERSION = Regex("[0-9]+[.][0-9]+[.][0-9]+")
        private val SHA256 = Regex("[a-f0-9]{64}")

        @JvmStatic
        @Suppress("DEPRECATION")
        fun code(info: PackageInfo): Long =
            if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else info.versionCode.toLong()

        @JvmStatic
        fun releaseMatches(tag: String, version: String, file: String, hash: String, size: Long): Boolean =
            VERSION.matches(version) && tag == "v$version" && file == "RemotePC-$version.apk" &&
                SHA256.matches(hash) && size in 1..MAX_BYTES

        private fun asset(release: JSONObject, name: String): JSONObject {
            val assets = release.getJSONArray("assets")
            for (index in 0 until assets.length()) {
                val item = assets.getJSONObject(index)
                if (name == item.optString("name") && item.optLong("id") > 0) return item
            }
            throw JSONException("GitHub Release nie zawiera $name")
        }

        private fun digest(file: File): String {
            val digest = MessageDigest.getInstance("SHA-256")
            file.inputStream().use { input ->
                val buffer = ByteArray(32_768)
                while (true) {
                    val count = input.read(buffer)
                    if (count == -1) break
                    digest.update(buffer, 0, count)
                }
            }
            return digest.digest().joinToString("") { byte -> "%02x".format(Locale.ROOT, byte.toInt() and 255) }
        }
    }
}
