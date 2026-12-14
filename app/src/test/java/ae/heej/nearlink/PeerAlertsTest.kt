package ae.heej.nearlink

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PeerAlertsTest {
    private val settings = PeerAlertSettings()

    @Test fun lowAlertFiresOnceAndRearmsAboveHysteresis() {
        val latch = AlertLatch()
        assertNull(latch.update(19, true, settings))
        assertEquals(PeerAlert.LOW, latch.update(19, false, settings))
        assertNull(latch.update(18, false, settings))
        assertNull(latch.update(25, false, settings))
        latch.update(26, false, settings)
        assertEquals(PeerAlert.LOW, latch.update(20, null, settings))
    }

    @Test fun fullAlertRearmsBelowNinetyFive() {
        val latch = AlertLatch()
        assertEquals(PeerAlert.FULL, latch.update(100, true, settings))
        assertNull(latch.update(100, false, settings))
        latch.update(94, false, settings)
        assertEquals(PeerAlert.FULL, latch.update(100, true, settings))
    }

    @Test fun disabledAlertsStayQuietButStillLatch() {
        val latch = AlertLatch()
        val quiet = settings.copy(low = false, full = false)
        assertNull(latch.update(10, false, quiet))
        assertNull(latch.update(10, false, settings))
    }

    @Test fun deviceSettingsRoundTripAndRejectMalformedText() {
        val own = PeerAlertSettings(low = false, threshold = 35, full = true)
        assertEquals(own, decodePeerAlertSettings(own.encode()))
        assertEquals(PeerAlertSettings(true, 50, false), decodePeerAlertSettings("1,99,0"))
        assertNull(decodePeerAlertSettings(null))
        assertNull(decodePeerAlertSettings("1,20"))
        assertNull(decodePeerAlertSettings("1,abc,1"))
    }

    @Test fun eachDeviceUsesItsOwnSettings() {
        val strict = settings.copy(threshold = 40)
        val a = AlertLatch()
        val b = AlertLatch()
        assertEquals(PeerAlert.LOW, a.update(35, false, strict))
        assertNull(b.update(35, false, settings))
    }

    @Test fun receiverSummaryListsConnectedDevicesOnly() {
        val snapshot = BridgeSnapshot(peers = mapOf(
            "a" to PeerSnapshot("a", "태블릿", ReceiveState.CONNECTED, lastReading = LastReading("a", "태블릿", 40, 1, charging = true)),
            "b" to PeerSnapshot("b", "휴대폰", ReceiveState.CONNECTED, lastReading = LastReading("b", "휴대폰", 85, 1, charging = false), alias = "업무폰"),
            "c" to PeerSnapshot("c", "꺼진 기기", ReceiveState.RETRYING, lastReading = LastReading("c", "꺼진 기기", 5, 1)),
            "d" to PeerSnapshot("d", "시계", ReceiveState.CONNECTED, lastReading = LastReading("d", "시계", 60, 1)),
            "e" to PeerSnapshot("e", "", ReceiveState.CONNECTED, lastReading = LastReading("e", "", 30, 1)),
        ))
        // A device with no name or nickname is called "Selected device", as in the app.
        assertEquals(listOf(
            ui(R.string.summary_device, ui(R.string.selected_device), 30),
            ui(R.string.summary_device, UiText.Raw("시계"), 60),
            ui(R.string.summary_device, UiText.Raw("업무폰"), 85),
            ui(R.string.summary_device_charging, UiText.Raw("태블릿"), 40),
        ), snapshot.receiverSummary())
        assertEquals(listOf(UiText.Plural(R.plurals.summary_waiting, 1)), BridgeSnapshot(peers = mapOf("c" to snapshot.peers["c"]!!)).receiverSummary())
        assertEquals(listOf(ui(R.string.summary_none)), BridgeSnapshot().receiverSummary())
    }
}
