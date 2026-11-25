package ae.heej.nearlink

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdateCheckerTest {
    @Test fun versionsCompareNumericallyAndIgnoreTheVPrefix() {
        assertTrue(isNewerVersion("0.3.0", "0.2.0"))
        assertTrue(isNewerVersion("v0.10.0", "0.9.9"))
        assertTrue(isNewerVersion("1.0", "0.9.9"))
        assertTrue(isNewerVersion("0.2.0.1", "0.2.0"))
        assertFalse(isNewerVersion("0.2.0", "0.2.0"))
        assertFalse(isNewerVersion("0.2", "0.2.0"))
        assertFalse(isNewerVersion("0.1.9", "0.2.0"))
    }

    @Test fun unexpectedTagsAreNeverUpdates() {
        for (tag in listOf("", "v", "latest", "0.3.0-beta", "1..2", "1.2.x", "1.2.3.4.5", "-1.0", "99999999999.0")) {
            assertFalse(tag, isNewerVersion(tag, "0.2.0"))
            assertNull(tag, releaseUrl(tag))
        }
        assertNull(releaseVersion(null))
    }

    @Test fun releaseUrlIsBuiltFromTheVersion() {
        assertEquals("https://github.com/LeeHeoJae/NearLink/releases/tag/0.3.0", releaseUrl("v0.3.0"))
        assertEquals("0.3.0", releaseVersion("v0.3.0"))
    }
}
