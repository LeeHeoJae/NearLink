package ae.heej.nearlink

import java.util.UUID
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ReceiverPlanningTest {
    @Test fun reconnectDelayDoublesFromFiveSecondsAndStopsAtFiveMinutes() {
        val delays = (0..6).map { ReconnectPolicy.delayMs(it) }
        assertEquals(listOf(5_000L, 10_000L, 20_000L, 40_000L, 80_000L, 160_000L, 300_000L), delays)
        assertEquals(300_000L, ReconnectPolicy.delayMs(50))
    }

    @Test fun onlyTheFirstTwoAttemptsUseTheBalancedScan() {
        assertTrue(ReconnectPolicy.balancedScan(0))
        assertTrue(ReconnectPolicy.balancedScan(1))
        assertFalse(ReconnectPolicy.balancedScan(2))
        assertFalse(ReconnectPolicy.balancedScan(10))
    }

    @Test fun aFullPeerIsSetUpInProtocolOrder() {
        assertEquals(
            listOf(
                SetupStep.JOIN, SetupStep.SESSION_HELLO, SetupStep.SESSION_READ, SetupStep.READ_LEVEL,
                SetupStep.READ_STATUS, SetupStep.SUBSCRIBE_LEVEL, SetupStep.SUBSCRIBE_STATUS, SetupStep.SESSION_ACK,
            ),
            setupPlan(hasHandshake = true, hasSession = true, hasStatus = true, levelNotifies = true, statusNotifies = true),
        )
    }

    @Test fun aPeerWithoutASessionSkipsTheHandshake() {
        assertEquals(
            listOf(SetupStep.JOIN, SetupStep.READ_LEVEL, SetupStep.READ_STATUS, SetupStep.SUBSCRIBE_LEVEL, SetupStep.SUBSCRIBE_STATUS),
            setupPlan(hasHandshake = true, hasSession = false, hasStatus = true, levelNotifies = true, statusNotifies = true),
        )
    }

    @Test fun aPlainBatteryServiceOnlyReadsAndSubscribesToTheLevel() {
        assertEquals(
            listOf(SetupStep.READ_LEVEL, SetupStep.SUBSCRIBE_LEVEL),
            setupPlan(hasHandshake = false, hasSession = false, hasStatus = false, levelNotifies = true, statusNotifies = false),
        )
        assertEquals(
            listOf(SetupStep.READ_LEVEL),
            setupPlan(hasHandshake = false, hasSession = false, hasStatus = false, levelNotifies = false, statusNotifies = false),
        )
    }

    @Test fun theSessionIsOpenedBeforeAnyReadAndAcknowledgedAfterTheSubscriptions() {
        val plan = setupPlan(hasHandshake = false, hasSession = true, hasStatus = true, levelNotifies = true, statusNotifies = true)
        assertTrue(plan.indexOf(SetupStep.SESSION_HELLO) < plan.indexOf(SetupStep.SESSION_READ))
        assertTrue(plan.indexOf(SetupStep.SESSION_READ) < plan.indexOf(SetupStep.READ_LEVEL))
        assertEquals(SetupStep.SESSION_ACK, plan.last())
        assertEquals(1, plan.count { it == SetupStep.SESSION_ACK })
    }

    @Test fun aSubscriptionIsOnlyPlannedForACharacteristicThatNotifies() {
        val plan = setupPlan(hasHandshake = true, hasSession = true, hasStatus = true, levelNotifies = false, statusNotifies = true)
        assertFalse(SetupStep.SUBSCRIBE_LEVEL in plan)
        assertTrue(SetupStep.SUBSCRIBE_STATUS in plan)
    }

    @Test fun aLevelIsAcceptedWhenItIsAPercentage() {
        val values = PeerValues()
        assertTrue(values.accept(BleIds.LEVEL, byteArrayOf(73)))
        assertEquals(73, values.level)
        assertTrue(values.accept(BleIds.LEVEL, byteArrayOf(0)))
        assertEquals(0, values.level)
        assertTrue(values.accept(BleIds.LEVEL, byteArrayOf(100)))
        assertEquals(100, values.level)
    }

    @Test fun anInvalidLevelIsRejectedAndKeepsTheLastGoodOne() {
        val values = PeerValues()
        values.accept(BleIds.LEVEL, byteArrayOf(60))
        assertFalse(values.accept(BleIds.LEVEL, byteArrayOf(101)))
        assertFalse(values.accept(BleIds.LEVEL, byteArrayOf(-1)))
        assertFalse(values.accept(BleIds.LEVEL, byteArrayOf()))
        assertEquals(60, values.level)
    }

    @Test fun aStatusFillsLevelChargingAndPlugged() {
        val values = PeerValues()
        assertTrue(values.accept(BleIds.STATUS, BatteryStatusCodec.encode(80, chargeState = 1, wired = true, wireless = false)))
        assertEquals(80, values.level)
        assertEquals(true, values.charging)
        assertEquals(true, values.plugged)
        assertTrue(values.accept(BleIds.STATUS, BatteryStatusCodec.encode(79, chargeState = 2, wired = false, wireless = false)))
        assertEquals(79, values.level)
        assertEquals(false, values.charging)
        assertEquals(false, values.plugged)
    }

    @Test fun aStatusWithoutALevelKeepsTheKnownLevel() {
        val values = PeerValues()
        values.accept(BleIds.LEVEL, byteArrayOf(55))
        // Flags 0: no level field. Power bits: battery present, charging.
        assertTrue(values.accept(BleIds.STATUS, byteArrayOf(0, 33, 0)))
        assertEquals(55, values.level)
        assertEquals(true, values.charging)
    }

    @Test fun aMalformedStatusChangesNothing() {
        val values = PeerValues()
        values.accept(BleIds.STATUS, BatteryStatusCodec.encode(40, chargeState = 1, wired = true, wireless = false))
        assertFalse(values.accept(BleIds.STATUS, byteArrayOf(2, 1)))
        assertEquals(40, values.level)
        assertEquals(true, values.charging)
        assertEquals(true, values.plugged)
    }

    @Test fun anUnknownCharacteristicIsRejected() {
        val values = PeerValues()
        assertFalse(values.accept(UUID.randomUUID(), byteArrayOf(50)))
        assertNull(values.level)
    }

    @Test fun clearForgetsEverything() {
        val values = PeerValues()
        values.accept(BleIds.STATUS, BatteryStatusCodec.encode(40, chargeState = 1, wired = true, wireless = false))
        values.clear()
        assertNull(values.level)
        assertNull(values.charging)
        assertNull(values.plugged)
    }
}
