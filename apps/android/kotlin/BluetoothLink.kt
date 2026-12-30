@file:Suppress("DEPRECATION", "OVERRIDE_DEPRECATION")

package com.keyhoarder.configurator

import android.bluetooth.*
import android.content.Context
import android.os.Build
import java.util.UUID
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit

class BluetoothLink(context: Context, device: BluetoothDevice, service: UUID, channel: UUID) : Link {
    private val reports = ArrayBlockingQueue<ByteArray>(640)
    private val completion = ArrayBlockingQueue<Int>(1)
    @Volatile private var lost = false
    private val callback = object : BluetoothGattCallback() {
        override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, state: Int) {
            if (state == BluetoothProfile.STATE_CONNECTED && status == 0) completion.offer(0)
            else if (state == BluetoothProfile.STATE_DISCONNECTED || status != 0) disconnect()
        }
        override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) { completion.offer(status) }
        override fun onDescriptorWrite(gatt: BluetoothGatt, d: BluetoothGattDescriptor, status: Int) {
            completion.offer(status)
        }
        override fun onCharacteristicWrite(gatt: BluetoothGatt, c: BluetoothGattCharacteristic, status: Int) {
            completion.offer(status)
        }
        override fun onCharacteristicChanged(gatt: BluetoothGatt, c: BluetoothGattCharacteristic, bytes: ByteArray) {
            if (c.uuid == channel && (bytes.size != 20 || !reports.offer(bytes))) disconnect()
        }
        override fun onCharacteristicChanged(gatt: BluetoothGatt, c: BluetoothGattCharacteristic) {
            if (Build.VERSION.SDK_INT < 33) onCharacteristicChanged(gatt, c, c.value.clone())
        }
    }
    private val gatt = device.connectGatt(context, false, callback, BluetoothDevice.TRANSPORT_LE)
        ?: error("Could not connect to the Bluetooth keyboard.")
    private val characteristic: BluetoothGattCharacteristic

    private fun disconnect() {
        lost = true
        completion.offer(-1)
        reports.offer(byteArrayOf())
    }

    private fun await(started: Boolean) {
        check(started && completion.poll(10, TimeUnit.SECONDS) == 0 && !lost) {
            "Bluetooth request failed. Check the keyboard is connected to this phone."
        }
    }

    init {
        try {
            await(true)
            await(gatt.discoverServices())
            val config = gatt.getService(service)
                ?: error("Bluetooth configuration is unavailable. Use USB or update the keyboard to KeyHoarder firmware with Bluetooth configuration support.")
            characteristic = config.getCharacteristic(channel)
                ?: error("Incompatible KeyHoarder Bluetooth service. Check the keyboard firmware.")
            check(gatt.setCharacteristicNotification(characteristic, true)) { "Bluetooth notifications unavailable." }
            val cccd = characteristic.getDescriptor(UUID.fromString("00002902-0000-1000-8000-00805f9b34fb"))
                ?: error("Bluetooth notifications unavailable.")
            val enable = BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
            await(if (Build.VERSION.SDK_INT >= 33) gatt.writeDescriptor(cccd, enable) == 0
                else { cccd.value = enable; gatt.writeDescriptor(cccd) })
        } catch (e: Exception) {
            close()
            throw e
        }
    }

    override fun write(data: ByteArray) {
        check(!lost) { "Bluetooth disconnected." }
        val mode = BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
        await(if (Build.VERSION.SDK_INT >= 33) gatt.writeCharacteristic(characteristic, data, mode) == 0
            else {
                characteristic.writeType = mode
                characteristic.value = data
                gatt.writeCharacteristic(characteristic)
            })
    }

    override fun read(ms: Int): ByteArray? {
        val data = reports.poll(ms.toLong(), TimeUnit.MILLISECONDS)
        check(!lost) { "Bluetooth disconnected." }
        return data
    }

    override fun close() {
        disconnect()
        gatt.close()
    }
}
