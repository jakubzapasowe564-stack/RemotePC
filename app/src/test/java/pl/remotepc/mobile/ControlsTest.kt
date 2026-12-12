package pl.remotepc.mobile

import android.webkit.JavascriptInterface
import org.junit.Assert.assertEquals
import org.junit.Test

class ControlsTest {
    @Test
    fun keepsTheWebInterfaceCallableAfterTheKotlinPort() {
        val exposed = MainActivity.Controls::class.java.declaredMethods
            .filter { it.isAnnotationPresent(JavascriptInterface::class.java) }
            .associate { it.name to it.parameterCount }
        assertEquals(
            mapOf(
                "githubAccess" to 0, "checkUpdate" to 0, "remoteState" to 0, "pair" to 2, "pairDevice" to 3,
                "selectDevice" to 1, "forget" to 0, "remote" to 2, "openSsh" to 3,
                "sync" to 1, "addClipboardTile" to 0, "setBackgroundClipboard" to 1,
                "wake" to 0, "cancelFile" to 0, "clearFolder" to 0, "ownClipboard" to 0,
                "receive" to 1, "refreshPermissions" to 0, "notifyAccess" to 0,
                "folder" to 0, "pickFile" to 0,
            ),
            exposed,
        )
    }
}
