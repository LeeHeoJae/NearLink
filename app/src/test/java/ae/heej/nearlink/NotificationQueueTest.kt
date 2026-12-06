package ae.heej.nearlink

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class NotificationQueueTest {
    private val level = BleIds.LEVEL
    private val status = BleIds.STATUS

    private fun NotificationQueue<String>.drain(): List<Pair<String, java.util.UUID>> =
        generateSequence { poll { true } }.map { it.key }.toList()

    @Test fun entriesLeaveInTheOrderTheyWereQueued() {
        val queue = NotificationQueue<String>()
        queue.put("a" to level, byteArrayOf(1))
        queue.put("b" to level, byteArrayOf(2))
        queue.put("a" to status, byteArrayOf(3))
        assertEquals(listOf("a" to level, "b" to level, "a" to status), queue.drain())
    }

    @Test fun aNewerValueReplacesTheOldOneButKeepsItsPlace() {
        val queue = NotificationQueue<String>()
        queue.put("a" to level, byteArrayOf(1))
        queue.put("b" to level, byteArrayOf(2))
        queue.put("a" to level, byteArrayOf(3))
        assertEquals(2, queue.size)
        val first = queue.poll { true }!!
        assertEquals("a" to level, first.key)
        assertArrayEquals(byteArrayOf(3), first.value)
    }

    @Test fun moveToBackSendsThatPeerLastAndKeepsItsOwnOrder() {
        val queue = NotificationQueue<String>()
        queue.put("a" to level, byteArrayOf(1))
        queue.put("a" to status, byteArrayOf(2))
        queue.put("b" to level, byteArrayOf(3))
        queue.moveToBack("a")
        assertEquals(listOf("b" to level, "a" to level, "a" to status), queue.drain())
    }

    @Test fun moveToBackForAPeerWithNothingQueuedChangesNothing() {
        val queue = NotificationQueue<String>()
        queue.put("a" to level, byteArrayOf(1))
        queue.moveToBack("zzz")
        assertEquals(listOf("a" to level), queue.drain())
    }

    @Test fun pollDropsEntriesThatCannotBeDeliveredAndReturnsTheNextOne() {
        val queue = NotificationQueue<String>()
        queue.put("a" to level, byteArrayOf(1))
        queue.put("b" to level, byteArrayOf(2))
        queue.put("c" to level, byteArrayOf(3))
        val next = queue.poll { it.first == "c" }
        assertEquals("c" to level, next?.key)
        assertEquals(0, queue.size)
    }

    @Test fun pollLeavesTheRestQueued() {
        val queue = NotificationQueue<String>()
        queue.put("a" to level, byteArrayOf(1))
        queue.put("b" to level, byteArrayOf(2))
        assertEquals("a" to level, queue.poll { true }?.key)
        assertEquals(1, queue.size)
    }

    @Test fun pollOnAnEmptyOrFullyRejectedQueueReturnsNull() {
        val queue = NotificationQueue<String>()
        assertNull(queue.poll { true })
        queue.put("a" to level, byteArrayOf(1))
        assertNull(queue.poll { false })
        assertEquals(0, queue.size)
    }

    @Test fun removingAPeerOnlyDropsItsEntries() {
        val queue = NotificationQueue<String>()
        queue.put("a" to level, byteArrayOf(1))
        queue.put("b" to level, byteArrayOf(2))
        queue.put("a" to status, byteArrayOf(3))
        queue.removePeer("a")
        assertEquals(listOf("b" to level), queue.drain())
    }

    @Test fun clearEmptiesTheQueue() {
        val queue = NotificationQueue<String>()
        queue.put("a" to level, byteArrayOf(1))
        queue.clear()
        assertEquals(0, queue.size)
    }
}
