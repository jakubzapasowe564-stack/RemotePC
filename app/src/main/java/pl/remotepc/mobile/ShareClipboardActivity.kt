package pl.remotepc.mobile

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.os.Bundle
import android.view.Gravity
import android.widget.TextView
import android.widget.Toast

open class ShareClipboardActivity : Activity() {
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        handleText()
    }

    protected open fun handleText() {
        val value = if (intent.type == "text/plain") {
            when (intent.action) {
                Intent.ACTION_SEND -> intent.getCharSequenceExtra(Intent.EXTRA_TEXT)
                Intent.ACTION_PROCESS_TEXT -> intent.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)
                else -> null
            }
        } else {
            null
        }
        receive(value, confirm = true)
    }

    protected fun receive(value: CharSequence?, confirm: Boolean) {
        if (value.isNullOrEmpty() || value.length > 48_000) {
            done("Brak tekstu do wysłania lub przekroczono limit.")
            return
        }
        val text = value.toString()
        if (text.toByteArray(Charsets.UTF_8).size > 48_000) {
            done("Limit tekstu to 48 kB.")
            return
        }
        val pc = ClipboardPeer(this)
        if (!pc.allowed()) {
            done("Otwórz aktualne RemotePC i sparuj komputer.")
            return
        }
        val token = pc.token()
        if (!confirm) {
            send(pc, token, text)
            return
        }
        AlertDialog.Builder(this)
            .setTitle("Wyślij do schowka PC")
            .setMessage("Komputer: ${pc.name()}\nDługość tekstu: ${text.length} znaków.")
            .setNegativeButton("Anuluj") { _, _ -> finish() }
            .setPositiveButton("Wyślij") { _, _ -> send(pc, token, text) }
            .setOnCancelListener { finish() }
            .show()
    }

    private fun send(pc: ClipboardPeer, token: String, text: String) {
        setContentView(
            TextView(this).apply {
                this.text = "Wysyłanie tekstu do komputera…"
                textSize = 17f
                gravity = Gravity.CENTER
            },
        )
        Thread({
            val message = try {
                val link = try {
                    pc.connect(false)
                } catch (_: Exception) {
                    pc.connect(true)
                }
                link.use { pc.exchange(it, token, "clipSet", "text", text) }
                "Wysłano do schowka na komputerze."
            } catch (_: Exception) {
                "Nie wysłano tekstu. Sprawdź połączenie z komputerem."
            }
            runOnUiThread { done(message) }
        }, "share-clipboard").start()
    }

    protected fun done(message: String) {
        if (isDestroyed) return
        Toast.makeText(this, message, Toast.LENGTH_LONG).show()
        finish()
    }
}
