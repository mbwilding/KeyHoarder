package com.keyhoarder.configurator

import android.Manifest.permission.BLUETOOTH_CONNECT
import android.app.AlertDialog
import android.app.PendingIntent
import android.bluetooth.BluetoothManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbManager
import android.os.Build
import android.os.Bundle
import dev.rune.RuneActivity
import java.lang.ref.WeakReference
import java.util.UUID
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit

class MainActivity : RuneActivity() {
    var permission: CompletableFuture<Boolean>? = null
    var picker: AlertDialog? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Devices.activity = WeakReference(this)
        Devices.bind()
    }

    override fun onDestroy() {
        permission?.complete(false)
        picker?.dismiss()
        super.onDestroy()
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == 100) {
            permission?.complete(grantResults.firstOrNull() == PERMISSION_GRANTED)
            permission = null
        }
    }
}

interface Link : AutoCloseable {
    fun write(data: ByteArray)
    fun read(ms: Int): ByteArray?
}

object Devices {
    @Volatile lateinit var activity: WeakReference<MainActivity>
    external fun bind()

    private fun host() = activity.get()?.takeUnless { it.isDestroyed || it.isFinishing }
        ?: error("Reopen KeyHoarder to connect.")
    private fun usb() = host().getSystemService(UsbManager::class.java)
        ?: error("This device does not support USB host mode.")
    private fun paired() = host().getSystemService(BluetoothManager::class.java)?.adapter
        ?.takeIf { it.isEnabled }?.bondedDevices ?: error("Turn on Bluetooth first.")

    fun usbId(path: String): Int = usb().deviceList[path]?.let { (it.vendorId shl 16) or it.productId } ?: 0

    fun usbDevices(ids: IntArray) = usb().deviceList.values
        .filter { ((it.vendorId shl 16) or it.productId) in ids }
        .map { it.deviceName }.toTypedArray()

    private fun bluetoothPermission(host: MainActivity) {
        if (Build.VERSION.SDK_INT < 31 || host.checkSelfPermission(BLUETOOTH_CONNECT) == PERMISSION_GRANTED) return
        val granted = CompletableFuture<Boolean>()
        host.runOnUiThread {
            if (host.isDestroyed || host.permission != null) granted.complete(false)
            else {
                host.permission = granted
                host.requestPermissions(arrayOf(BLUETOOTH_CONNECT), 100)
            }
        }
        check(granted.get(90, TimeUnit.SECONDS)) { "Allow Nearby devices to connect over Bluetooth." }
    }

    @Synchronized fun choose(bluetooth: Boolean, ids: IntArray): Array<String>? {
        val host = host()
        val choices = if (bluetooth) {
            bluetoothPermission(host)
            paired().filter { it.type != android.bluetooth.BluetoothDevice.DEVICE_TYPE_CLASSIC }
                .map { arrayOf(it.address, it.name ?: "Bluetooth") }.sortedBy { it[1] }
                .also { check(it.isNotEmpty()) { "Pair the keyboard in Android Bluetooth settings first." } }
        } else {
            usbDevices(ids).map { arrayOf(it, usb().deviceList[it]?.productName ?: "USB") }
                .also { check(it.isNotEmpty()) { "Connect a supported keyboard with a USB data cable." } }
        }
        if (!bluetooth && choices.size == 1) return choices.first()
        val result = CompletableFuture<Array<String>?>()
        host.runOnUiThread {
            if (host.isDestroyed || host.isFinishing || result.isDone) result.complete(null)
            else host.picker = AlertDialog.Builder(host)
                .setTitle(if (bluetooth) "Paired Bluetooth devices" else "USB keyboards")
                .setItems(choices.map { it[1] }.toTypedArray()) { _, i -> result.complete(choices[i]) }
                .setNegativeButton(android.R.string.cancel, null)
                .setOnDismissListener { result.complete(null) }
                .show()
        }
        return try { result.get(120, TimeUnit.SECONDS) }
        finally { host.runOnUiThread { host.picker?.dismiss() } }
    }

    private fun usbPermission(manager: UsbManager, device: UsbDevice) {
        if (manager.hasPermission(device)) return
        val context = host().applicationContext
        val action = context.packageName + ".USB." + device.deviceId
        val ready = CompletableFuture<Boolean>()
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(ctx: Context, intent: Intent) {
                ready.complete(manager.hasPermission(device))
            }
        }
        val flags = if (Build.VERSION.SDK_INT >= 33) Context.RECEIVER_NOT_EXPORTED else 0
        context.registerReceiver(receiver, IntentFilter(action), flags)
        try {
            val intent = Intent(action).setPackage(context.packageName)
            val answer = PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_IMMUTABLE)
            manager.requestPermission(device, answer)
            check(ready.get(90, TimeUnit.SECONDS)) { "USB access was denied." }
        } finally {
            context.unregisterReceiver(receiver)
        }
    }

    fun open(path: String, bluetooth: Boolean, service: String, channel: String, descriptor: ByteArray): Link {
        if (bluetooth) {
            val device = paired().firstOrNull { it.address == path } ?: error("Pair the keyboard again.")
            return BluetoothLink(host().applicationContext, device, UUID.fromString(service), UUID.fromString(channel))
        }
        val manager = usb()
        val device = manager.deviceList[path] ?: error("Keyboard disconnected.")
        usbPermission(manager, device)
        return UsbLink(manager, device, descriptor)
    }
}
