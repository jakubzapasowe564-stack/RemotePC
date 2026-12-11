package pl.remotepc.mobile

import android.content.ClipDescription
import android.content.ClipboardManager
import android.view.Gravity
import android.widget.TextView
import kotlin.math.roundToInt

/** Reads the clipboard after an explicit Quick Settings or notification tap. */
class SendCopiedTextActivity : ShareClipboardActivity() {
    private var handled = false

    override fun handleText() {
        val title = TextView(this).apply {
            text = "RemotePC · wysyłanie schowka"
            textSize = 17f
            gravity = Gravity.CENTER
            minHeight = (84 * resources.displayMetrics.density).roundToInt()
        }
        setContentView(title)
        title.postDelayed({
            if (!handled && !isFinishing) {
                handled = true
                done("Android nie udostępnił schowka. Spróbuj ponownie.")
            }
        }, 2200)
    }

    override fun onWindowFocusChanged(focused: Boolean) {
        super.onWindowFocusChanged(focused)
        if (focused && !handled) window.decorView.postDelayed(::copyFocused, 100)
    }

    private fun copyFocused() {
        if (handled || isFinishing || !hasWindowFocus()) return
        handled = true
        try {
            val clip = getSystemService(ClipboardManager::class.java).primaryClip
            when {
                clip == null || clip.itemCount == 0 -> done("Schowek telefonu jest pusty.")
                clip.description.extras?.getBoolean(ClipDescription.EXTRA_IS_SENSITIVE, false) == true ->
                    done("Ten tekst został oznaczony jako poufny.")
                else -> receive(clip.getItemAt(0).text, confirm = false)
            }
        } catch (_: SecurityException) {
            done("Android odmówił odczytu schowka.")
        }
    }
}
