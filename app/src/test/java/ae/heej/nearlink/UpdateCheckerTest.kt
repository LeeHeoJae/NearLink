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

    @Test fun aFinishedCheckStopsCheckingAndKeepsTheAutoCheckChoice() {
        val checking = UpdateState(autoCheck = false, checking = true)
        val done = checking.afterCheck("0.3.0", "0.2.0", dismissedVersion = null, manual = true)
        assertFalse(done.checking)
        assertFalse(done.autoCheck)
        assertEquals("0.3.0", done.available)
        assertNull(done.outcome)
    }

    @Test fun aDismissedBannerStaysHiddenOnlyForThatVersion() {
        val state = UpdateState(checking = true)
        assertTrue(state.afterCheck("0.3.0", "0.2.0", dismissedVersion = "0.3.0", manual = false).dismissed)
        assertFalse(state.afterCheck("0.4.0", "0.2.0", dismissedVersion = "0.3.0", manual = false).dismissed)
    }

    @Test fun onlyAManualCheckReportsTheOutcome() {
        val state = UpdateState(checking = true)
        assertEquals(UpdateOutcome.UP_TO_DATE, state.afterCheck("0.2.0", "0.2.0", null, manual = true).outcome)
        assertEquals(UpdateOutcome.FAILED, state.afterCheck(null, "0.2.0", null, manual = true).outcome)
        assertNull(state.afterCheck("0.2.0", "0.2.0", null, manual = false).outcome)
        assertNull(state.afterCheck(null, "0.2.0", null, manual = false).outcome)
    }

    @Test fun anUnreadableInstalledVersionNeverOffersAnUpdate() {
        val done = UpdateState(checking = true).afterCheck(null, null, null, manual = true)
        assertFalse(done.checking)
        assertNull(done.available)
        assertEquals(UpdateOutcome.FAILED, done.outcome)
    }

    @Test fun releaseUrlIsBuiltFromTheVersion() {
        assertEquals("https://github.com/LeeHeoJae/NearLink/releases/tag/0.3.0", releaseUrl("v0.3.0"))
        assertEquals("0.3.0", releaseVersion("v0.3.0"))
    }
}
