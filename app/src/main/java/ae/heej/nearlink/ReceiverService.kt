package ae.heej.nearlink

import android.app.Service
import android.bluetooth.BluetoothStatusCodes
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.le.BluetoothLeScanner
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Intent
import android.content.Context
import android.content.BroadcastReceiver
import android.content.IntentFilter
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.ParcelUuid
import android.util.Log
import java.util.UUID
import ae.heej.nearlink.BleIds.BAS
import ae.heej.nearlink.BleIds.CCC
import ae.heej.nearlink.BleIds.HANDSHAKE
import ae.heej.nearlink.BleIds.LEVEL
import ae.heej.nearlink.BleIds.SESSION
import ae.heej.nearlink.BleIds.STATUS
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

class ReceiverService : Service() {
    private val connections = mutableMapOf<String, PeerConnection>()
    private data class Operation(val characteristic: BluetoothGattCharacteristic, val subscribe: Boolean, val handshake: Boolean = false, val stop: Boolean = false, val sessionStep: Int = 0, val recover: Boolean = false)

    private val bluetoothReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.getIntExtra(BluetoothAdapter.EXTRA_STATE, BluetoothAdapter.ERROR) == BluetoothAdapter.STATE_ON) {
                connections.values.toList().forEach { it.resume() }
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(bluetoothReceiver, IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED), Context.RECEIVER_EXPORTED)
        else registerReceiver(bluetoothReceiver, IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED))
        BridgeStatus.initialize(this)
        startForeground(Notifications.RECEIVER_ID, receiverNotification(BridgeStatus.state.value.receiverSummary().resolve(this)))
        // The ongoing notification shows connected devices' latest levels, updated only when the summary changes.
        summaryJob = scope.launch {
            BridgeStatus.state.map { it.receiverSummary() }.distinctUntilChanged().collect { summary ->
                Notifications.update(this@ReceiverService, Notifications.RECEIVER_ID, receiverNotification(summary.resolve(this@ReceiverService)))
            }
        }
    }

    private val scope = MainScope()
    private var summaryJob: Job? = null
    private fun receiverNotification(summary: String) = Notifications.connection(this, getString(R.string.receiver_title), summary)

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val address = intent?.getStringExtra("address")?.uppercase(java.util.Locale.ROOT)
        when (intent?.action) {
            ACTION_SEND_ONLY -> address?.let { target ->
                if (!BridgeSession.sendsOnlyTo(this, target)) return@let
                connections.remove(target)?.close()
                if (connections.isEmpty()) stopSelf()
            }
            ACTION_STOP_PEER -> {
                if (address == null) connections.values.toList().forEach { it.requestPeerStop() }
                else if (!BridgeSession.contains(this, address)) connections[address]?.requestPeerStop() ?: run {
                    BridgeSession.removePeer(this, address)
                    BridgeStatus.peerStopped(this, address, confirmed = false)
                    if (BridgeSession.savedPeers(this).isEmpty() && connections.isEmpty()) { stopService(Intent(this, BatteryService::class.java)); stopSelf() }
                }
            }
            ACTION_REMOVE_LOCAL -> address?.let { target ->
                if (BridgeSession.contains(this, target)) return@let
                connections.remove(target)?.close()
                BridgeStatus.peerStopped(this, target, confirmed = true)
                if (BridgeSession.savedPeers(this).isEmpty() && connections.isEmpty()) stopSelf()
            }
            ACTION_RECOVERY_PAUSE -> address?.let { connections[it]?.pauseForRecoveryDelayed() }
            else -> {
                val targets = if (address != null) setOf(address) else BridgeSession.receivingPeers(this)
                targets.forEach { target ->
                    if (BridgeSession.contains(this, target) && !BridgeSession.sendsOnlyTo(this, target)) {
                        connections[target]?.takeIf { it.isStopping() }?.let { old ->
                            connections.remove(target)
                            old.close()
                        }
                        connections.getOrPut(target) { PeerConnection(target) }.start()
                    }
                }
                if (targets.isEmpty()) stopSelf()
            }
        }
        return START_STICKY
    }

    override fun onDestroy() {
        scope.cancel()
        unregisterReceiver(bluetoothReceiver)
        connections.values.toList().forEach { it.close() }
        connections.clear()
        super.onDestroy()
    }
    override fun onBind(intent: Intent?): IBinder? = null

    private inner class PeerConnection(val address: String) {
        @Volatile private var gatt: BluetoothGatt? = null
        private var device: BluetoothDevice? = null
        private var peerName = ""
        private val handler = Handler(Looper.getMainLooper())
        @Volatile private var stopping = false
        private val reconnect = Runnable { scanForPeer() }
        private var reconnectAttempts = 0
        private var scanner: BluetoothLeScanner? = null
        private var scanning = false
        // GATT discovery and reads are serialized on the main handler.
        private var discovering = false
        private var reading = false
        private var rediscoverPending = false
        private val operations = java.util.ArrayDeque<Operation>()
        private var activeOperation: Operation? = null
        private var sessionClient: SessionHandshake.Client? = null
        private var streamReady = false
        private var lastLevel: Int? = null
        private var charging: Boolean? = null
        private var plugged: Boolean? = null
        private var stopRequested = false
        private var recoveryRequested = false
        private var recoveryPausedUntil = 0L
        private var lastRecoveryAttempt = 0L
        private val deferredRecovery = Runnable { requestProfileRecovery() }
        private val stopTimeout = Runnable { finishStop() }
        private val heartbeat = object : Runnable {
            override fun run() {
                if (stopping || stopRequested) return
                val active = gatt
                val characteristic = active?.getService(BAS)?.getCharacteristic(HANDSHAKE)
                if (active != null && characteristic != null && activeOperation?.handshake != true && operations.none { it.handshake }) {
                    operations.add(Operation(characteristic, false, handshake = true))
                    if (streamReady && sessionClient != null) active.getService(BAS)?.getCharacteristic(SESSION)?.let {
                        operations.add(Operation(it, false))
                    }
                    if (activeOperation == null && !discovering) runNextOperation(active)
                }
                handler.postDelayed(this, BleTimings.HEARTBEAT_MS)
            }
        }

        private fun finishStop(confirmed: Boolean = false) {
            handler.removeCallbacks(stopTimeout)
            if (BridgeSession.contains(this@ReceiverService, address)) {
                close()
                connections.remove(address, this)
                return
            }
            BridgeSession.removePeer(this@ReceiverService, address)
            BridgeStatus.peerStopped(this@ReceiverService, address, confirmed)
            close()
            connections.remove(address)
            if (BridgeSession.savedPeers(this@ReceiverService).isEmpty() && connections.isEmpty()) {
                stopService(Intent(this@ReceiverService, BatteryService::class.java))
                stopSelf()
            }
        }

        fun requestPeerStop() {
            stopRequested = true
            handler.removeCallbacks(heartbeat)
            handler.postDelayed(stopTimeout, BleTimings.STOP_TIMEOUT_MS)
            val active = gatt
            val characteristic = active?.getService(BAS)?.getCharacteristic(HANDSHAKE)
            if (active == null || characteristic == null || discovering) { finishStop(); return }
            operations.clear()
            operations.addFirst(Operation(characteristic, false, handshake = true, stop = true))
            if (activeOperation == null) runNextOperation(active)
        }

        private val operationTimeout = Runnable { scheduleReconnect(ui(R.string.recv_timeout)) }

        private fun armTimeout() {
            handler.removeCallbacks(operationTimeout)
            handler.postDelayed(operationTimeout, BleTimings.OPERATION_TIMEOUT_MS)
        }

        private fun resetOperations() {
            handler.removeCallbacks(operationTimeout)
            operations.clear()
            activeOperation = null
            sessionClient = null
            streamReady = false
            lastLevel = null
            charging = null
            plugged = null
        }

        private val scanTimeout = Runnable {
            if (scanning) {
                Log.i(TAG, "peer advertisement not found; trying a direct connection")
                stopScan()
                connect()
            }
        }

        private val scanCallback = object : ScanCallback() {
            override fun onScanResult(callbackType: Int, result: ScanResult) {
                handler.post {
                    if (!scanning || stopping || device == null || device != result.device) return@post
                    Log.i(TAG, "paired peer advertising battery service")
                    stopScan()
                    connect()
                }
            }

            override fun onScanFailed(errorCode: Int) {
                handler.post {
                    if (!scanning || stopping) return@post
                    Log.e(TAG, "scan failed: $errorCode")
                    stopScan()
                    scheduleReconnect(ui(R.string.recv_scan_failed))
                }
            }
        }


        fun start() {
            if (stopping) return
            try {
                val adapter = getSystemService(BluetoothManager::class.java).adapter
                if (adapter == null || !adapter.isEnabled) {
                    BridgeStatus.receivePeer(address, ReceiveState.WAITING_FOR_BLUETOOTH, ui(R.string.recv_bt_off_retry))
                    return
                }
                val selected = adapter.bondedDevices.firstOrNull { it.address.equals(address, true) }
                if (selected == null) {
                    BridgeStatus.receivePeer(address, ReceiveState.ERROR, ui(R.string.recv_paired_not_found))
                    return
                }
                if (device == selected && (gatt != null || scanning)) {
                    BridgeStatus.receivePeer(address, when {
                        streamReady -> ReceiveState.CONNECTED
                        scanning -> ReceiveState.SEARCHING
                        else -> ReceiveState.CONNECTING
                    })
                    return
                }
                device = selected
                peerName = (if (Build.VERSION.SDK_INT >= 30) selected.alias else selected.name) ?: getString(R.string.unnamed_device)
                BridgeStatus.selectPeer(address, peerName)
                handler.removeCallbacks(heartbeat)
                handler.postDelayed(heartbeat, BleTimings.HEARTBEAT_MS)
                scanForPeer()
            } catch (e: SecurityException) {
                BridgeStatus.receivePeer(address, ReceiveState.ERROR, ui(R.string.check_nearby_perm))
            }
        }
        fun isStopping(): Boolean = stopping || stopRequested
        fun resume() { if (gatt == null && !scanning) start() }
        fun pauseForRecoveryDelayed() { handler.postDelayed({ pauseForRecovery() }, BleTimings.RECOVERY_START_DELAY_MS) }
        private fun fail() {
            close()
            connections.remove(address, this)
        }
        fun close() {
            stopping = true
            stopScan()
            handler.removeCallbacksAndMessages(null)
            try { gatt?.disconnect(); gatt?.close() } catch (e: SecurityException) { Log.e(TAG, "close failed", e) }
            gatt = null
        }
        private fun scanForPeer() {
            val peer = device ?: return
            if (stopping || scanning || android.os.SystemClock.elapsedRealtime() < recoveryPausedUntil) return
            try {
                val adapter = getSystemService(BluetoothManager::class.java).adapter
                val activeScanner = if (adapter != null && adapter.isEnabled) adapter.bluetoothLeScanner else null
                scanner = activeScanner
                if (activeScanner == null) {
                    Log.e(TAG, "BLE scanner unavailable")
                    if (adapter == null || !adapter.isEnabled) {
                        scheduleReconnect(ui(R.string.recv_bt_off_retry), waitingForBluetooth = true)
                    } else scheduleReconnect(ui(R.string.recv_scan_unavailable))
                    return
                }
                val filter = ScanFilter.Builder().setDeviceAddress(peer.address).setServiceUuid(ParcelUuid(BAS)).build()
                // Balanced is enough for a single address-filtered peer and keeps the radio duty cycle
                // low; LOW_LATENCY made up over half of this app's scans and adds load on shared BLE scanning.
                val mode = if (reconnectAttempts < 2) ScanSettings.SCAN_MODE_BALANCED else ScanSettings.SCAN_MODE_LOW_POWER
                val settings = ScanSettings.Builder().setScanMode(mode).build()
                scanning = true
                activeScanner.startScan(listOf(filter), settings, scanCallback)
                BridgeStatus.receivePeer(address, ReceiveState.SEARCHING)
                handler.postDelayed(scanTimeout, BleTimings.SCAN_TIMEOUT_MS)
                Log.i(TAG, "waiting for paired peer battery advertisement")
            } catch (e: SecurityException) {
                Log.e(TAG, "scan permission denied", e)
                BridgeStatus.receivePeer(address, ReceiveState.ERROR, ui(R.string.recv_allow_nearby_reconnect))
                fail()
            } catch (e: IllegalStateException) {
                Log.e(TAG, "scan unavailable", e)
                stopScan()
                scheduleReconnect()
            }
        }

        private fun stopScan() {
            handler.removeCallbacks(scanTimeout)
            if (!scanning) return
            scanning = false
            try { scanner?.stopScan(scanCallback) }
            catch (e: SecurityException) { Log.e(TAG, "stop scan permission denied", e) }
            scanner = null
        }

        private fun connect() {
            val peer = device ?: return
            if (stopping) return
            try {
                handler.removeCallbacks(reconnect)
                val old = gatt
                gatt = null
                old?.close()
                discovering = false
                reading = false
                rediscoverPending = false
                resetOperations()
                armTimeout()
                gatt = peer.connectGatt(this@ReceiverService, false, callback, BluetoothDevice.TRANSPORT_LE)
                if (gatt == null) {
                    Log.e(TAG, "connection request failed")
                    scheduleReconnect()
                } else {
                    BridgeStatus.receivePeer(address, ReceiveState.CONNECTING)
                    Log.i(TAG, "connection requested")
                }
            } catch (e: SecurityException) {
                Log.e(TAG, "connect permission denied", e)
                BridgeStatus.receivePeer(address, ReceiveState.ERROR, ui(R.string.recv_allow_nearby_reconnect))
                fail()
            }
        }

        private fun scheduleReconnect(detail: UiText? = null, waitingForBluetooth: Boolean = false) {
            if (stopping) return
            recoveryRequested = false
            handler.removeCallbacks(deferredRecovery)
            BridgeStatus.receivePeer(address, if (waitingForBluetooth) ReceiveState.WAITING_FOR_BLUETOOTH else ReceiveState.RETRYING, detail)
            handler.removeCallbacks(reconnect)
            resetOperations()
            val failed = gatt
            gatt = null
            discovering = false
            reading = false
            rediscoverPending = false
            try { failed?.disconnect(); failed?.close() }
            catch (e: SecurityException) { Log.e(TAG, "failed client cleanup denied", e) }
            val delay = minOf(BleTimings.RECONNECT_MAX_MS, BleTimings.RECONNECT_BASE_MS shl minOf(reconnectAttempts++, 6))
            handler.postDelayed(reconnect, delay)
        }

        private fun pauseForRecovery() {
            if (stopping || stopRequested || device == null) return
            val now = android.os.SystemClock.elapsedRealtime()
            if (now < recoveryPausedUntil) return
            lastRecoveryAttempt = now
            recoveryRequested = false
            handler.removeCallbacks(deferredRecovery)
            recoveryPausedUntil = now + BleTimings.RECOVERY_PAUSE_MS
            handler.removeCallbacks(reconnect)
            handler.removeCallbacks(heartbeat)
            stopScan()
            resetOperations()
            val old = gatt
            gatt = null
            discovering = false
            reading = false
            rediscoverPending = false
            try { old?.disconnect(); old?.close() }
            catch (e: SecurityException) { Log.e(TAG, "recovery disconnect denied", e) }
            BridgeStatus.receivePeer(address, ReceiveState.RETRYING, ui(R.string.recv_refresh))
            Log.i(TAG, "pausing connection to refresh system battery profile")
            handler.postDelayed(reconnect, BleTimings.RECOVERY_PAUSE_MS)
            handler.postDelayed(heartbeat, BleTimings.RECOVERY_PAUSE_MS + BleTimings.HEARTBEAT_MS)
        }

        private val callback = object : BluetoothGattCallback() {
            override fun onServiceChanged(gatt: BluetoothGatt) {
                handler.post {
                    if (stopping || gatt !== this@PeerConnection.gatt) return@post
                    if (streamReady) recoveryRequested = true
                    streamReady = false
                    sessionClient = null
                    BridgeStatus.receivePeer(address, ReceiveState.READING)
                    Log.i(TAG, "peer services changed; rediscovery requested")
                    if (discovering || reading) rediscoverPending = true else startDiscovery(gatt)
                }
            }

            override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, newState: Int) {
                handler.post {
                    if (stopping || gatt !== this@PeerConnection.gatt) return@post
                    Log.i(TAG, "state=$newState status=$status")
                    try {
                        if (newState == BluetoothProfile.STATE_CONNECTED && status == BluetoothGatt.GATT_SUCCESS) {
                            startDiscovery(gatt)
                        } else if (newState == BluetoothProfile.STATE_DISCONNECTED || status != BluetoothGatt.GATT_SUCCESS) {
                            scheduleReconnect()
                        }
                    } catch (e: SecurityException) { Log.e(TAG, "connection error", e) }
                }
            }

            override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
                handler.post { handleServicesDiscovered(gatt, status) }
            }

            override fun onCharacteristicRead(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, value: ByteArray, status: Int) {
                handler.post { handleRead(gatt, characteristic, value, status) }
            }

            @Suppress("DEPRECATION", "OVERRIDE_DEPRECATION")
            override fun onCharacteristicRead(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, status: Int) {
                val value = characteristic.value?.copyOf()
                handler.post { handleRead(gatt, characteristic, value, status) }
            }

            override fun onCharacteristicWrite(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, status: Int) {
                handler.post {
                    if (stopping || gatt !== this@PeerConnection.gatt) return@post
                    val operation = activeOperation ?: return@post
                    if (!operation.handshake || operation.characteristic !== characteristic) return@post
                    if (operation.recover) {
                        if (status == BluetoothGatt.GATT_SUCCESS) pauseForRecovery()
                        else {
                            Log.i(TAG, "peer does not support battery profile recovery: $status")
                            finishOperation(gatt)
                        }
                        return@post
                    }
                    if (operation.stop) {
                        if (status != BluetoothGatt.GATT_SUCCESS) Log.w(TAG, "Stop request rejected: $status")
                        finishStop(status == BluetoothGatt.GATT_SUCCESS)
                        return@post
                    }
                    if (status != BluetoothGatt.GATT_SUCCESS) {
                        if (sessionClient != null) { scheduleReconnect(ui(R.string.recv_verify_failed)); return@post }
                        Log.w(TAG, "Reciprocal setup was not accepted: $status")
                    }
                    if (operation.sessionStep == 3) sessionClient?.written()
                    finishOperation(gatt)
                }
            }

            override fun onDescriptorWrite(gatt: BluetoothGatt, descriptor: BluetoothGattDescriptor, status: Int) {
                handler.post {
                    if (stopping || gatt !== this@PeerConnection.gatt) return@post
                    val operation = activeOperation ?: return@post
                    if (!operation.subscribe || operation.characteristic !== descriptor.characteristic) return@post
                    Log.i(TAG, "subscription callback characteristic=${descriptor.characteristic.uuid} descriptor=${descriptor.uuid} status=$status")
                    if (status != BluetoothGatt.GATT_SUCCESS) { scheduleReconnect(ui(R.string.recv_notify_failed)); return@post }
                    finishOperation(gatt)
                }
            }

            override fun onCharacteristicChanged(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, value: ByteArray) {
                val snapshot = value.copyOf()
                handler.post { if (!stopping && gatt === this@PeerConnection.gatt) acceptLoggedValue("notification", characteristic.uuid, snapshot) }
            }

            @Suppress("DEPRECATION", "OVERRIDE_DEPRECATION")
            override fun onCharacteristicChanged(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic) {
                val snapshot = characteristic.value?.copyOf() ?: return
                handler.post { if (!stopping && gatt === this@PeerConnection.gatt) acceptLoggedValue("notification", characteristic.uuid, snapshot) }
            }
        }

        private fun startDiscovery(active: BluetoothGatt) {
            if (stopping || active !== gatt || discovering || reading) return
            try {
                discovering = true
                armTimeout()
                BridgeStatus.receivePeer(address, ReceiveState.READING)
                if (!active.discoverServices()) { discovering = false; scheduleReconnect() }
            } catch (e: SecurityException) {
                discovering = false
                Log.e(TAG, "service discovery denied", e)
                BridgeStatus.receivePeer(address, ReceiveState.ERROR, ui(R.string.recv_allow_nearby_reconnect))
                fail()
            }
        }

        private fun handleServicesDiscovered(active: BluetoothGatt, status: Int) {
            if (stopping || active !== gatt || !discovering) return
            discovering = false
            Log.i(TAG, "services discovered status=$status")
            if (status != BluetoothGatt.GATT_SUCCESS) { scheduleReconnect(); return }
            if (rediscoverPending) {
                rediscoverPending = false
                startDiscovery(active)
                return
            }
            val service = active.getService(BAS)
            if (service == null) { Log.e(TAG, "BAS missing"); scheduleReconnect(ui(R.string.recv_no_bas)); return }
            val level = service.getCharacteristic(LEVEL)
            if (level == null) { scheduleReconnect(ui(R.string.recv_no_level)); return }
            lastLevel = null
            charging = null
            plugged = null
            operations.clear()
            streamReady = false
            val session = service.getCharacteristic(SESSION)
            sessionClient = session?.let {
                SessionHandshake.Client(UUID.randomUUID().mostSignificantBits.let { id -> if (id == 0L) 1L else id })
            }
            service.getCharacteristic(HANDSHAKE)?.let { operations.add(Operation(it, false, true)) }
            if (session != null) {
                operations.add(Operation(session, false, handshake = true, sessionStep = 1))
                operations.add(Operation(session, false))
            }
            operations.add(Operation(level, false))
            service.getCharacteristic(STATUS)?.let { operations.add(Operation(it, false)) }
            for (uuid in listOf(LEVEL, STATUS)) {
                service.getCharacteristic(uuid)?.let {
                    if (it.properties and (BluetoothGattCharacteristic.PROPERTY_NOTIFY or BluetoothGattCharacteristic.PROPERTY_INDICATE) != 0) {
                        operations.add(Operation(it, true))
                    }
                }
            }
            if (session != null) operations.add(Operation(session, false, handshake = true, sessionStep = 3))
            runNextOperation(active)
        }

        private fun finishSetup() {
            if (lastLevel == null || activeOperation != null || operations.isNotEmpty() || discovering || rediscoverPending) return
            if (sessionClient?.ready == false) return
            streamReady = true
            handler.removeCallbacks(operationTimeout)
            BridgeStatus.receivePeer(address, ReceiveState.CONNECTED)
            Log.i(TAG, "stream ready sessionVerified=${sessionClient != null}")
            requestProfileRecovery()
        }

        private fun requestProfileRecovery() {
            if (!recoveryRequested || stopping || stopRequested || !streamReady || sessionClient == null) return
            val active = gatt ?: return
            val characteristic = active.getService(BAS)?.getCharacteristic(HANDSHAKE) ?: return
            val now = android.os.SystemClock.elapsedRealtime()
            // Allow the other device's acceptance window to expire before retrying.
            val delay = RecoveryTiming.outgoingDelay(now, lastRecoveryAttempt)
            if (delay > 0 || activeOperation != null || operations.isNotEmpty() || discovering) {
                handler.removeCallbacks(deferredRecovery)
                handler.postDelayed(deferredRecovery, if (delay > 0) delay else BleTimings.RECOVERY_RETRY_MS)
                return
            }
            recoveryRequested = false
            lastRecoveryAttempt = now
            operations.add(Operation(characteristic, false, handshake = true, recover = true))
            runNextOperation(active)
        }

        @Suppress("DEPRECATION")
        private fun runNextOperation(active: BluetoothGatt) {
            if (stopping || active !== gatt) return
            val operation = operations.pollFirst()
            activeOperation = operation
            reading = operation != null
            if (operation == null) {
                if (rediscoverPending) { rediscoverPending = false; startDiscovery(active) }
                else if (streamReady) handler.removeCallbacks(operationTimeout)
                else {
                    armTimeout()
                    finishSetup()
                }
                return
            }
            try {
                armTimeout()
                val accepted = if (operation.handshake) {
                    val payload = when (operation.sessionStep) {
                        1 -> sessionClient?.hello()
                        3 -> sessionClient?.acknowledgement()
                        else -> byteArrayOf(if (operation.stop) 4 else if (operation.recover) 3 else 1)
                    } ?: run { scheduleReconnect(ui(R.string.recv_session_failed)); return }
                    if (Build.VERSION.SDK_INT >= 33) active.writeCharacteristic(operation.characteristic, payload, BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT) == BluetoothStatusCodes.SUCCESS
                    else {
                        operation.characteristic.writeType = BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
                        operation.characteristic.value = payload
                        active.writeCharacteristic(operation.characteristic)
                    }
                } else if (!operation.subscribe) active.readCharacteristic(operation.characteristic) else {
                    val descriptor = operation.characteristic.getDescriptor(CCC)
                    if (descriptor == null || !active.setCharacteristicNotification(operation.characteristic, true)) false
                    else {
                        val value = if (operation.characteristic.properties and BluetoothGattCharacteristic.PROPERTY_NOTIFY != 0)
                            BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE else BluetoothGattDescriptor.ENABLE_INDICATION_VALUE
                        if (Build.VERSION.SDK_INT >= 33) active.writeDescriptor(descriptor, value) == BluetoothStatusCodes.SUCCESS
                        else { descriptor.value = value; active.writeDescriptor(descriptor) }
                    }
                }
                if (!operation.handshake) {
                    Log.i(TAG, "${if (operation.subscribe) "subscription" else "read"} request characteristic=${operation.characteristic.uuid} accepted=$accepted")
                }
                if (!accepted) {
                    if (operation.stop) finishStop()
                    else if (operation.recover) finishOperation(active)
                    else if (operation.handshake && sessionClient == null) finishOperation(active)
                    else scheduleReconnect(ui(R.string.recv_request_failed))
                }
            } catch (e: SecurityException) {
                BridgeStatus.receivePeer(address, ReceiveState.ERROR, ui(R.string.recv_allow_nearby_reconnect))
                fail()
            }
        }

        private fun finishOperation(active: BluetoothGatt) {
            activeOperation = null
            runNextOperation(active)
        }

        private fun handleRead(active: BluetoothGatt, characteristic: BluetoothGattCharacteristic, value: ByteArray?, status: Int) {
            if (stopping || active !== gatt) return
            val operation = activeOperation ?: return
            if (operation.subscribe || operation.characteristic !== characteristic) return
            Log.i(TAG, "read callback characteristic=${characteristic.uuid} status=$status value=${value.diagnosticValue()}")
            val valid = if (characteristic.uuid == SESSION) value != null && sessionClient?.acceptReady(value) == true
                else value != null && acceptLoggedValue("read", characteristic.uuid, value)
            if (status != BluetoothGatt.GATT_SUCCESS || !valid) {
                scheduleReconnect(ui(R.string.recv_read_failed))
                return
            }
            finishOperation(active)
        }

        private fun acceptLoggedValue(source: String, uuid: UUID, value: ByteArray): Boolean {
            val accepted = acceptValue(uuid, value)
            if (accepted && source == "notification" && uuid == LEVEL) {
                sessionClient?.notified()
                if (!streamReady) finishSetup()
            }
            Log.i(TAG, "value source=$source characteristic=$uuid value=${value.diagnosticValue()} accepted=$accepted level=$lastLevel charging=$charging plugged=$plugged")
            return accepted
        }

        private fun acceptValue(uuid: UUID, value: ByteArray): Boolean {
            when (uuid) {
                LEVEL -> {
                    val level = value.firstOrNull()?.toInt()?.and(255) ?: return false
                    if (level !in 0..100) return false
                    lastLevel = level
                }
                STATUS -> {
                    val status = BatteryStatusCodec.decode(value) ?: return false
                    status.level?.let { lastLevel = it }
                    charging = status.charging
                    plugged = status.plugged
                }
                else -> return false
            }
            val level = lastLevel ?: return true
            val peer = device ?: return false
            try {
                BridgeStatus.recordReading(this@ReceiverService, peer.address, peerName, level, charging, plugged, connected = streamReady)
                reconnectAttempts = 0
            } catch (e: SecurityException) {
                BridgeStatus.receivePeer(address, ReceiveState.ERROR, ui(R.string.recv_allow_nearby_reconnect))
                fail()
                return false
            }
            return true
        }

    }

    companion object {
        const val ACTION_SEND_ONLY = "ae.heej.nearlink.SEND_ONLY"
        const val ACTION_STOP_PEER = "ae.heej.nearlink.STOP_PEER"
        const val ACTION_REMOVE_LOCAL = "ae.heej.nearlink.REMOVE_LOCAL"
        const val ACTION_RECOVERY_PAUSE = "ae.heej.nearlink.RECOVERY_PAUSE"
        private const val TAG = "BatteryBleReceiver"
    }
}
