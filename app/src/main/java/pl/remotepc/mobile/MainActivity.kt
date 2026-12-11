package pl.remotepc.mobile

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.app.NotificationManager
import android.app.StatusBarManager
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ComponentName
import android.content.Intent
import android.content.UriPermission
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.Icon
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.provider.Settings
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.view.inputmethod.InputMethodManager
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import java.io.ByteArrayInputStream
import java.io.IOException
import kotlin.math.roundToInt
import org.json.JSONObject

class MainActivity : Activity() {
    private lateinit var root: FrameLayout
    private lateinit var web: WebView
    private var splash: View? = null
    private var gate: ScrollView? = null
    private lateinit var releaseName: TextView
    private lateinit var detail: TextView
    private lateinit var install: Button
    private lateinit var progress: ProgressBar
    private lateinit var updater: Updater
    private lateinit var live: LiveLink
    private var saveName = ""
    private var motionNotice = 0L
    private var foreground = false
    private var lastClipboard: String? = null
    private var clipboardInitialized = false
    private val clipboardListener = ClipboardManager.OnPrimaryClipChangedListener(::syncClipboard)
    private var loaded = false
    private var installing = false
    private val timer = Handler(Looper.getMainLooper())

    private val clipboardTick = object : Runnable {
        override fun run() {
            syncClipboard()
            if (foreground) timer.postDelayed(this, 1500)
        }
    }

    private val recheck = object : Runnable {
        override fun run() {
            updater.check()
            timer.postDelayed(this, 60_000)
        }
    }

    @Suppress("DEPRECATION")
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        root = FrameLayout(this).apply {
            setBackgroundColor(BG)
            setOnApplyWindowInsetsListener { view, insets ->
                view.setPadding(
                    insets.systemWindowInsetLeft, insets.systemWindowInsetTop,
                    insets.systemWindowInsetRight, insets.systemWindowInsetBottom,
                )
                insets.consumeSystemWindowInsets()
            }
        }
        if (Build.VERSION.SDK_INT < 35) {
            window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_LAYOUT_STABLE or
                View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
        }
        setContentView(root)
        web = WebView(this).apply { setBackgroundColor(BG) }
        root.addView(web)
        updater = Updater(this)
        live = LiveLink(this)
        saveName = state?.getString("saveName", "").orEmpty()
        configureWeb()
        when {
            updater.required() -> showGate()
            ReleaseConfig.BASE.isEmpty() -> loadUi()
            else -> {
                val wordmark = TextView(this).apply {
                    text = "RemotePC"
                    gravity = Gravity.CENTER
                    setTypeface(Typeface.DEFAULT, Typeface.BOLD)
                    setTextColor(ACCENT)
                    textSize = 26f
                }
                root.addView(wordmark)
                splash = wordmark
            }
        }
    }

    override fun onResume() {
        super.onResume()
        foreground = true
        if (hasWindowFocus()) focusedWindow = this
        if (getPreferences(0).getBoolean(ClipboardPeer.BACKGROUND, false) && ClipboardPeer(this).allowed()) {
            backgroundClipboard(true)
        }
        clipboard().addPrimaryClipChangedListener(clipboardListener)
        timer.removeCallbacks(clipboardTick)
        timer.postDelayed(clipboardTick, 4500)
        live.active(true)
        updater.check()
        timer.removeCallbacks(recheck)
        timer.postDelayed(recheck, 60_000)
        reportPermissions()
    }

    override fun onPause() {
        foreground = false
        if (focusedWindow === this) focusedWindow = null
        clipboard().removePrimaryClipChangedListener(clipboardListener)
        timer.removeCallbacks(clipboardTick)
        live.active(false)
        timer.removeCallbacks(recheck)
        super.onPause()
    }

    override fun onDestroy() {
        timer.removeCallbacksAndMessages(null)
        live.close()
        updater.close()
        web.removeJavascriptInterface("Phone")
        root.removeView(web)
        web.destroy()
        super.onDestroy()
    }

    override fun onSaveInstanceState(state: Bundle) {
        super.onSaveInstanceState(state)
        state.putString("saveName", saveName)
    }

    override fun onWindowFocusChanged(focused: Boolean) {
        super.onWindowFocusChanged(focused)
        if (focused && foreground) focusedWindow = this else if (focusedWindow === this) focusedWindow = null
        if (focused) syncClipboard()
    }

    @Suppress("DEPRECATION", "OVERRIDE_DEPRECATION")
    override fun onBackPressed() {
        if (updater.required()) return
        web.evaluateJavascript("typeof rpcBack==='function' && rpcBack()") { result ->
            if (result != "true" && !updater.required()) finish()
        }
    }

    internal fun locked(): Boolean = ::updater.isInitialized && updater.required()

    internal fun event(kind: String, data: JSONObject) {
        runOnUiThread {
            if (isDestroyed || locked() || !loaded) return@runOnUiThread
            web.evaluateJavascript("window.rpcEvent && rpcEvent(" + JSONObject.quote(kind) + "," + data + ")", null)
        }
    }

    internal fun motionError(message: String?) {
        val now = SystemClock.elapsedRealtime()
        if (now - motionNotice > 4000) {
            motionNotice = now
            event("error", LiveLink.`object`("message", message))
        }
    }

    private fun clipboard(): ClipboardManager = getSystemService(ClipboardManager::class.java)

    private fun clipActive(): Boolean =
        foreground && hasWindowFocus() && !locked() && ::live.isInitialized && !live.server() &&
            live.usable() && getPreferences(0).getBoolean("liveSync", false)

    private fun clipboardText(): String? {
        val clip = clipboard().primaryClip ?: return null
        if (clip.itemCount == 0 || clip.description.extras?.getBoolean(SENSITIVE_CLIP, false) == true) return null
        val text = clip.getItemAt(0).text?.toString() ?: return null
        return text.takeIf { it.toByteArray(Charsets.UTF_8).size <= 48_000 }
    }

    private fun sensitiveClipboard(): Boolean =
        clipboard().primaryClipDescription?.extras?.getBoolean(SENSITIVE_CLIP, false) == true

    private fun backgroundClipboard(enabled: Boolean) {
        val service = Intent(this, ClipboardSyncService::class.java)
        if (!enabled) {
            stopService(service)
            return
        }
        try {
            startForegroundService(service)
        } catch (error: RuntimeException) {
            if (error !is SecurityException && error !is IllegalStateException) throw error
            getPreferences(0).edit().putBoolean(ClipboardPeer.BACKGROUND, false).apply()
            event("error", LiveLink.`object`("message", "Android nie uruchomił schowka w tle."))
        }
    }

    private fun syncClipboard() {
        if (!clipActive() || sensitiveClipboard()) return
        val current = clipboardText()
        if (current != null && current == ClipboardSyncService.lastReceived) {
            lastClipboard = current
            ClipboardSyncService.lastReceived = null
        }
        if (!clipboardInitialized) {
            lastClipboard = current
            clipboardInitialized = true
        }
        live.syncClipboard(current, lastClipboard)
    }

    internal fun clipboardSent(text: String) {
        runOnUiThread {
            if (clipActive() && clipboardText() == text) lastClipboard = text
        }
    }

    internal fun applySyncedClipboard(expected: String?, received: String) {
        runOnUiThread {
            if (clipActive() && !sensitiveClipboard() && clipboardText() == expected) setClipboard(received)
        }
    }

    internal fun setClipboard(text: String) {
        runOnUiThread {
            if (!clipActive()) return@runOnUiThread
            lastClipboard = text
            clipboardInitialized = true
            if (text != clipboardText()) clipboard().setPrimaryClip(ClipData.newPlainText("RemotePC", text))
        }
    }

    private fun configureWeb() {
        web.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
        }
        web.addJavascriptInterface(Controls(), "Phone")
        web.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) = true

            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse {
                val address = request.url.toString()
                if (address.startsWith(ASSETS)) {
                    val name = address.removePrefix(ASSETS)
                    val mime = ASSET_TYPES[name]
                    if (mime != null) {
                        try {
                            return WebResourceResponse(mime, "UTF-8", assets.open(name))
                        } catch (_: IOException) {
                            // Return the same response as for other unavailable assets.
                        }
                    }
                }
                return WebResourceResponse(
                    "text/plain", "UTF-8", 404, "Not found", emptyMap(), ByteArrayInputStream(ByteArray(0)),
                )
            }
        }
    }

    internal fun finishCheck() {
        splash?.let(root::removeView)
        splash = null
        if (updater.required()) showGate() else loadUi()
    }

    private fun loadUi() {
        if (loaded) return
        loaded = true
        web.loadUrl(ASSETS + "index.html")
    }

    private fun whenUnlocked(action: () -> Unit) {
        runOnUiThread {
            if (!isDestroyed && !updater.required()) action()
        }
    }

    internal fun githubAccessResult(text: String) {
        if (updater.required() && gate != null) message(text) else toast(text)
    }

    private fun githubAccess() {
        val token = EditText(this).apply {
            setSingleLine(true)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            hint = "github_pat_…"
        }
        val dialog = AlertDialog.Builder(this)
            .setTitle("Aktualizacje GitHub")
            .setMessage("Podaj token ograniczony do repozytorium RemotePC z dostępem Contents: Read-only.")
            .setView(token).setNegativeButton("Anuluj", null)
            .setNeutralButton("Usuń token") { _, _ -> updater.setToken("") }
            .setPositiveButton("Zapisz", null).create()
        dialog.window?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        dialog.show()
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            val value = token.text.toString().trim()
            if (!GITHUB_TOKEN.matches(value)) {
                token.error = "Wpisz token GitHub z ograniczonym dostępem."
                return@setOnClickListener
            }
            token.setText("")
            dialog.dismiss()
            updater.setToken(value)
        }
    }

    private fun ssh(user: String, port: Int, copy: Boolean) {
        val address = live.sshAddress()
        if (!foreground || !IPV4.matches(address)) return
        if (!SSH_USER.matches(user) || port !in 1..65535) {
            event("error", LiveLink.`object`("message", "Podaj nazwę użytkownika SSH i port od 1 do 65535."))
            return
        }
        val target = "$user@$address"
        if (!copy) {
            try {
                startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("ssh://$target:$port")))
                return
            } catch (_: ActivityNotFoundException) {
                // Leave the connection command in the clipboard when no SSH client is installed.
            }
        }
        clipboard().setPrimaryClip(ClipData.newPlainText("SSH", "ssh -p $port $target"))
        val message = if (copy) "Skopiowano polecenie SSH." else "Brak klienta SSH. Skopiowano polecenie do schowka."
        event("notice", LiveLink.`object`("message", message))
    }

    inner class Controls {
        @JavascriptInterface
        fun githubAccess() = whenUnlocked { this@MainActivity.githubAccess() }

        @JavascriptInterface
        fun remoteState() = whenUnlocked(live::state)

        @JavascriptInterface
        fun pair(code: String, ip: String) = whenUnlocked { live.pair(code, ip) }

        @JavascriptInterface
        fun pairDevice(code: String, address: String, role: String) = whenUnlocked {
            clipboardInitialized = false
            live.pair(code, address, role)
        }

        @JavascriptInterface
        fun selectDevice(id: String) = whenUnlocked {
            clipboardInitialized = false
            live.select(id)
        }

        @JavascriptInterface
        fun forget() = whenUnlocked {
            clipboardInitialized = false
            live.forget()
        }

        @JavascriptInterface
        fun remote(op: String, json: String) = whenUnlocked {
            if (!foreground || json.length > 90_000) return@whenUnlocked
            if (op in REMOTE_ACTIONS || (op in CLIPBOARD_ACTIONS && getPreferences(0).getBoolean("liveSync", false))) {
                live.action(op, json)
            }
        }

        @JavascriptInterface
        fun openSsh(user: String, port: Int, copy: Boolean) = whenUnlocked { ssh(user, port, copy) }

        @JavascriptInterface
        fun sync(enabled: Boolean) = whenUnlocked {
            getPreferences(0).edit().putBoolean("liveSync", enabled).apply()
            clipboardInitialized = false
            live.state()
            syncClipboard()
        }

        @JavascriptInterface
        fun addClipboardTile() = whenUnlocked { this@MainActivity.addClipboardTile() }

        @JavascriptInterface
        fun setBackgroundClipboard(enabled: Boolean) = whenUnlocked {
            if (enabled && !live.paired()) return@whenUnlocked
            getPreferences(0).edit().putBoolean(ClipboardPeer.BACKGROUND, enabled).apply()
            backgroundClipboard(enabled)
            live.state()
        }

        @JavascriptInterface
        fun wake() = whenUnlocked(live::wake)

        @JavascriptInterface
        fun cancelFile() = whenUnlocked(live::cancelFile)

        @JavascriptInterface
        fun clearFolder() = whenUnlocked {
            for (permission in contentResolver.persistedUriPermissions) {
                try { releaseFolder(permission) } catch (_: SecurityException) { }
            }
            reportPermissions()
        }

        @JavascriptInterface
        fun ownClipboard() = whenUnlocked {
            if (!clipActive()) return@whenUnlocked
            val text = clipboardText()
            if (text == null) {
                event("error", LiveLink.`object`("message", "Brak tekstu w schowku telefonu."))
            } else {
                event("localClip", LiveLink.`object`("text", text))
            }
        }

        @JavascriptInterface
        fun receive(name: String) = whenUnlocked { this@MainActivity.receive(name) }

        @JavascriptInterface
        fun refreshPermissions() = whenUnlocked(::reportPermissions)

        @JavascriptInterface
        fun notifyAccess() = whenUnlocked(::notificationAccess)

        @JavascriptInterface
        fun folder() = whenUnlocked {
            openPicker(
                Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                    .addFlags(FILE_PERMISSIONS or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION),
                FOLDER,
            )
        }

        @JavascriptInterface
        fun pickFile() = whenUnlocked {
            openPicker(Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE), PICK)
        }
    }

    private fun addClipboardTile() {
        if (Build.VERSION.SDK_INT < 33) {
            event("error", LiveLink.`object`(
                "message", "Otwórz edycję szybkich ustawień i dodaj kafelek „Wyślij schowek na PC”.",
            ))
            return
        }
        try {
            getSystemService(StatusBarManager::class.java).requestAddTileService(
                ComponentName(this, ClipboardTile::class.java),
                "Wyślij schowek na PC",
                Icon.createWithResource(this, R.drawable.ic_clipboard_send),
                mainExecutor,
            ) { result ->
                if (result == StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ADDED ||
                    result == StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ALREADY_ADDED
                ) {
                    event("notice", LiveLink.`object`("message", "Kafelek jest w szybkich ustawieniach Androida."))
                }
            }
        } catch (_: RuntimeException) {
            event("error", LiveLink.`object`("message", "Otwórz edycję szybkich ustawień i dodaj kafelek ręcznie."))
        }
    }

    private fun receive(name: String) {
        if (!live.usable() || name.isEmpty() || name.startsWith('.') || '/' in name || '\\' in name) return
        for (permission in contentResolver.persistedUriPermissions) {
            if (!permission.isWritePermission) continue
            try {
                val target = DocumentsContract.createDocument(
                    contentResolver, documentInTree(permission.uri), "application/octet-stream", name,
                )
                if (target != null) {
                    live.file(target, name, upload = false, created = true)
                    return
                }
            } catch (_: Exception) {
                // Try another writable folder before opening the picker.
            }
        }
        saveName = name
        openPicker(
            Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                .setType("application/octet-stream").putExtra(Intent.EXTRA_TITLE, name),
            SAVE_FILE,
        )
    }

    private fun notificationAccess() {
        val permission = Manifest.permission.POST_NOTIFICATIONS
        val settings = Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED) {
            if (getPreferences(0).getBoolean("askedNotify", false) && !shouldShowRequestPermissionRationale(permission)) {
                startActivity(settings)
            } else {
                getPreferences(0).edit().putBoolean("askedNotify", true).apply()
                requestPermissions(arrayOf(permission), NOTICE)
            }
        } else if (!notificationsEnabled()) {
            startActivity(settings)
        } else {
            reportPermissions()
        }
    }

    private fun notificationsEnabled(): Boolean = getSystemService(NotificationManager::class.java).areNotificationsEnabled()

    @Suppress("DEPRECATION")
    private fun openPicker(intent: Intent, code: Int) {
        try {
            startActivityForResult(intent, code)
        } catch (_: ActivityNotFoundException) {
            toast("Brak systemowego selektora plików.")
        }
    }

    private fun reportPermissions() {
        if (!loaded || updater.required()) return
        val tree = contentResolver.persistedUriPermissions.firstOrNull { it.isWritePermission }?.uri
        val folder = if (tree == null) "" else try {
            displayName(documentInTree(tree)) ?: "Wybrany folder"
        } catch (_: RuntimeException) {
            "Wybrany folder"
        }
        val permissions = JSONObject().put("notifications", notificationsEnabled())
            .put("folder", folder.isNotEmpty()).put("folderName", folder)
        web.evaluateJavascript("window.rpcPermissions && rpcPermissions(" + JSONObject.quote(permissions.toString()) + ")", null)
    }

    private fun documentInTree(tree: Uri): Uri =
        DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))

    private fun displayName(uri: Uri): String? {
        return try {
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null).use { rows ->
                if (rows != null && rows.moveToFirst() && !rows.isNull(0)) rows.getString(0) else null
            }
        } catch (_: RuntimeException) {
            null
        }
    }

    private fun releaseFolder(permission: UriPermission) {
        val read = if (permission.isReadPermission) Intent.FLAG_GRANT_READ_URI_PERMISSION else 0
        val write = if (permission.isWritePermission) Intent.FLAG_GRANT_WRITE_URI_PERMISSION else 0
        contentResolver.releasePersistableUriPermission(permission.uri, read or write)
    }

    override fun onRequestPermissionsResult(code: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(code, permissions, results)
        reportPermissions()
    }

    @Suppress("DEPRECATION", "OVERRIDE_DEPRECATION")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        super.onActivityResult(request, result, data)
        if (request == INSTALL_ACCESS) {
            if (updater.required()) {
                if (packageManager.canRequestPackageInstalls()) beginInstall()
                else message("Aby zainstalować pobrany pakiet, zezwól RemotePC na instalowanie aplikacji.")
            }
            return
        }
        if (updater.required() || result != RESULT_OK || data == null) return
        val uri = data.data ?: return
        when (request) {
            FOLDER -> {
                val flags = data.flags and FILE_PERMISSIONS
                try {
                    if (flags and Intent.FLAG_GRANT_WRITE_URI_PERMISSION == 0) throw SecurityException()
                    contentResolver.takePersistableUriPermission(uri, flags)
                    contentResolver.persistedUriPermissions.filter { it.uri != uri }.forEach(::releaseFolder)
                } catch (_: SecurityException) {
                    toast("Nie udało się zapisać dostępu do folderu.")
                }
                reportPermissions()
            }
            SAVE_FILE -> if (saveName.isNotEmpty()) {
                live.file(uri, saveName, upload = false, created = true)
                saveName = ""
            }
            PICK -> {
                val name = displayName(uri) ?: "Wybrany plik"
                if (live.paired()) {
                    live.file(uri, name, upload = true, created = false)
                } else {
                    web.evaluateJavascript("window.rpcFile && rpcFile(" + JSONObject.quote(name) + ")", null)
                }
            }
        }
    }

    private fun toast(text: String) = Toast.makeText(this, text, Toast.LENGTH_LONG).show()

    private fun dp(value: Int): Int = (resources.displayMetrics.density * value).roundToInt()

    private fun label(box: LinearLayout, text: String, size: Int, color: Int): TextView =
        TextView(this).apply {
            this.text = text
            setTextColor(color)
            textSize = size.toFloat()
            setPadding(0, dp(6), 0, dp(6))
            box.addView(this)
        }

    private fun showGate() {
        if (isDestroyed) return
        if (gate == null) {
            getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(web.windowToken, 0)
            web.visibility = View.GONE
            val panel = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(26), dp(32), dp(26), dp(32))
            }
            gate = ScrollView(this).apply {
                setBackgroundColor(BG)
                isFillViewport = true
                addView(panel)
                root.addView(this)
            }
            label(panel, "RemotePC", 21, ACCENT).setTypeface(Typeface.DEFAULT, Typeface.BOLD)
            releaseName = label(panel, "", 13, MUTED).apply { setPadding(0, dp(34), 0, dp(4)) }
            label(panel, "Zainstaluj aktualizację", 34, WHITE)
            detail = label(panel, "", 16, MUTED).apply { setPadding(0, dp(8), 0, dp(18)) }
            progress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
                progressTintList = ColorStateList.valueOf(ACCENT)
                visibility = View.GONE
                panel.addView(this)
            }
            install = Button(this).apply {
                text = "Pobierz i zainstaluj"
                setAllCaps(false)
                setTextColor(BG)
                background = GradientDrawable().apply {
                    setColor(ACCENT)
                    cornerRadius = dp(14).toFloat()
                }
                val sizing = LinearLayout.LayoutParams(-1, dp(52)).apply { topMargin = dp(12) }
                panel.addView(this, sizing)
                setOnClickListener { beginInstall() }
            }
            panel.addView(Button(this).apply {
                text = "Dostęp do GitHuba"
                setAllCaps(false)
                setOnClickListener { githubAccess() }
            })
            message("Do dalszego korzystania z RemotePC potrzebna jest nowsza wersja aplikacji.")
        }
        releaseName.text = "WYMAGANA WERSJA   /   " + updater.versionLabel()
    }

    @Suppress("DEPRECATION")
    private fun beginInstall() {
        if (installing || !updater.required()) return
        if (!packageManager.canRequestPackageInstalls()) {
            val settings = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:$packageName"))
            try {
                startActivityForResult(settings, INSTALL_ACCESS)
            } catch (_: ActivityNotFoundException) {
                message("W ustawieniach Androida zezwól RemotePC na instalowanie aplikacji.")
            }
            return
        }
        installing = true
        install.isEnabled = false
        progress.visibility = View.VISIBLE
        progress.isIndeterminate = true
        detail.text = "Przygotowywanie aktualizacji…"
        updater.download()
    }

    internal fun bytes(percentage: Int) {
        if (gate == null || !installing) return
        progress.isIndeterminate = false
        progress.progress = percentage
        detail.text = "Pobieranie aktualizacji · $percentage%"
    }

    internal fun message(text: String) {
        if (gate == null) return
        installing = false
        detail.text = text
        install.isEnabled = true
        progress.visibility = View.GONE
    }

    internal fun launchInstaller() {
        if (isDestroyed) return
        message("Dokończ instalację w oknie Androida. Po anulowaniu możesz spróbować ponownie.")
        val uri = UpdateFile.URI
        val intent = Intent(Intent.ACTION_VIEW).setDataAndType(uri, UpdateFile.MIME)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        intent.clipData = ClipData.newRawUri("RemotePC", uri)
        try {
            startActivity(intent)
        } catch (error: RuntimeException) {
            if (error !is ActivityNotFoundException && error !is SecurityException) throw error
            message("Android nie otworzył instalatora. Sprawdź uprawnienie do instalowania aplikacji.")
        }
    }

    companion object {
        private const val ASSETS = "https://remotepc.invalid/"
        private const val NOTICE = 14
        private const val FOLDER = 15
        private const val PICK = 16
        private const val INSTALL_ACCESS = 17
        private const val SAVE_FILE = 18
        private const val BG = 0xff101012.toInt()
        private const val WHITE = 0xfff6f3ef.toInt()
        private const val MUTED = 0xffb7b2ae.toInt()
        private const val ACCENT = 0xffff9862.toInt()
        private const val FILE_PERMISSIONS = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        private const val SENSITIVE_CLIP = "android.content.extra.IS_SENSITIVE"

        private val ASSET_TYPES = mapOf(
            "index.html" to "text/html",
            "live.js" to "application/javascript",
            "icons.js" to "application/javascript",
            "app.js" to "application/javascript",
            "style.css" to "text/css",
            "sans.ttf" to "font/ttf",
        )
        private val REMOTE_ACTIONS = setOf(
            "move", "click", "paste", "apps", "files", "launch", "stop", "power",
            "tasks", "launchEntry", "terminate", "deviceInfo", "serverMetrics", "serverServices",
            "serverLogs", "serverControl", "serverFolders",
        )
        private val CLIPBOARD_ACTIONS = setOf("clipSet", "clipGet")
        private val GITHUB_TOKEN = Regex("github_pat_[A-Za-z0-9_]{20,250}")
        private val IPV4 = Regex("[0-9.]+")
        private val SSH_USER = Regex("[A-Za-z0-9_][A-Za-z0-9_.-]{0,62}")

        private var focusedWindow: MainActivity? = null

        internal fun ownsClipboardFocus(): Boolean =
            focusedWindow?.let { it::live.isInitialized && !it.live.server() } == true
    }
}
