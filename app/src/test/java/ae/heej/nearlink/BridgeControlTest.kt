package ae.heej.nearlink

import org.junit.Assert.assertEquals
import org.junit.Test

class BridgeControlTest {
    @Test fun controlRequestsRequireAuthenticatedBond() {
        for (command in 1..5) {
            assertEquals(BridgeControl.Command.REJECT, BridgeControl.accept(byteArrayOf(command.toByte()), false, true, true))
        }
    }

    @Test fun joiningRequiresCurrentPeerOrActivePreparation() {
        assertEquals(BridgeControl.Command.JOIN, BridgeControl.accept(byteArrayOf(1), true, false, true))
        assertEquals(BridgeControl.Command.JOIN, BridgeControl.accept(byteArrayOf(1), true, true, false))
        assertEquals(BridgeControl.Command.REJECT, BridgeControl.accept(byteArrayOf(1), true, false, false))
    }

    @Test fun onlyCurrentPeerCanStopAndMalformedCommandsAreRejected() {
        assertEquals(BridgeControl.Command.STOP, BridgeControl.accept(byteArrayOf(2), true, true, false))
        assertEquals(BridgeControl.Command.REJECT, BridgeControl.accept(byteArrayOf(2), true, false, true))
        assertEquals(BridgeControl.Command.REJECT, BridgeControl.accept(byteArrayOf(), true, true, true))
        assertEquals(BridgeControl.Command.REJECT, BridgeControl.accept(byteArrayOf(2, 1), true, true, true))
        assertEquals(BridgeControl.Command.REJECT, BridgeControl.accept(byteArrayOf(6), true, true, true))
    }

    @Test fun peerScopedStopRequiresAuthenticatedCurrentPeer() {
        assertEquals(BridgeControl.Command.STOP, BridgeControl.accept(byteArrayOf(4), true, true, false))
        assertEquals(BridgeControl.Command.REJECT, BridgeControl.accept(byteArrayOf(4), true, false, true))
        assertEquals(BridgeControl.Command.REJECT, BridgeControl.accept(byteArrayOf(4), false, true, true))
    }

    @Test fun recoveryRequiresAuthenticatedCurrentPeer() {
        assertEquals(BridgeControl.Command.RECOVER, BridgeControl.accept(byteArrayOf(3), true, true, false))
        assertEquals(BridgeControl.Command.REJECT, BridgeControl.accept(byteArrayOf(3), true, false, true))
        assertEquals(BridgeControl.Command.REJECT, BridgeControl.accept(byteArrayOf(3), false, true, false))
    }

    @Test fun rejectionReasonNamesWhyARequestWasRefused() {
        assertEquals("link is not an authenticated bonded write", BridgeControl.rejectionReason(byteArrayOf(5), false, true, true))
        assertEquals("malformed command length=0", BridgeControl.rejectionReason(byteArrayOf(), true, true, true))
        assertEquals("unknown command=6", BridgeControl.rejectionReason(byteArrayOf(6), true, true, true))
        assertEquals("peer is not saved on this device and preparation is not open",
            BridgeControl.rejectionReason(byteArrayOf(5), true, false, false))
        assertEquals("command=2 needs a current peer", BridgeControl.rejectionReason(byteArrayOf(2), true, false, true))
    }

    @Test fun receiverOnlyJoinRequiresPreparationOrAnExistingAuthenticatedPeer() {
        assertEquals(BridgeControl.Command.JOIN_RECEIVER, BridgeControl.accept(byteArrayOf(5), true, false, true))
        assertEquals(BridgeControl.Command.JOIN_RECEIVER, BridgeControl.accept(byteArrayOf(5), true, true, false))
        assertEquals(BridgeControl.Command.REJECT, BridgeControl.accept(byteArrayOf(5), true, false, false))
        assertEquals(BridgeControl.Command.REJECT, BridgeControl.accept(byteArrayOf(5), false, true, true))
        assertEquals(BridgeControl.Command.REJECT, BridgeControl.accept(byteArrayOf(5, 0), true, true, true))
    }
}
