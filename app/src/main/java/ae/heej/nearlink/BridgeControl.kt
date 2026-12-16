package ae.heej.nearlink

/** Control requests are accepted only on an encrypted, bonded link. */
internal object BridgeControl {
    enum class Command { JOIN, JOIN_RECEIVER, STOP, RECOVER, REJECT }

    fun accept(value: ByteArray, authenticated: Boolean, currentPeer: Boolean, prepared: Boolean): Command {
        if (!authenticated || value.size != 1) return Command.REJECT
        return when (value[0].toInt()) {
            1 -> if (currentPeer || prepared) Command.JOIN else Command.REJECT
            2 -> if (currentPeer) Command.STOP else Command.REJECT
            3 -> if (currentPeer) Command.RECOVER else Command.REJECT
            4 -> if (currentPeer) Command.STOP else Command.REJECT
            5 -> if (currentPeer || prepared) Command.JOIN_RECEIVER else Command.REJECT
            else -> Command.REJECT
        }
    }

    /**
     * Why [accept] refused a request, for the log. Contains no addresses or values. Release builds
     * strip info logs, so the caller logs this at warning level.
     */
    fun rejectionReason(value: ByteArray, authenticated: Boolean, currentPeer: Boolean, prepared: Boolean): String = when {
        !authenticated -> "link is not an authenticated bonded write"
        value.size != 1 -> "malformed command length=${value.size}"
        value[0].toInt() !in 1..5 -> "unknown command=${value[0].toInt()}"
        currentPeer || prepared -> "command=${value[0].toInt()} needs a current peer"
        else -> "peer is not saved on this device and preparation is not open"
    }
}
