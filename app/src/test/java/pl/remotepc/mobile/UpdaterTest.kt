package pl.remotepc.mobile

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdaterTest {
    @Test fun validatesPublicReleaseManifest() {
        val sha = "ab".repeat(32)
        assertTrue(Updater.releaseMatches("v2.1.1", "2.1.1", "RemotePC-2.1.1.apk", sha, 1000))
        assertFalse(Updater.releaseMatches("v2.1.1", "2.1.1", "../RemotePC-2.1.1.apk", sha, 1000))
        assertFalse(Updater.releaseMatches("v2.1.2", "2.1.1", "RemotePC-2.1.1.apk", sha, 1000))
        assertFalse(Updater.releaseMatches("v2.1.1", "2.1.1", "RemotePC-2.1.1.apk", "wrong", 1000))
        assertFalse(Updater.releaseMatches("v2.1.1", "2.1.1", "RemotePC-2.1.1.apk", sha, 0))
    }
}
