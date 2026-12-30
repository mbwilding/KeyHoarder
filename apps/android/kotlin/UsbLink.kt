package com.keyhoarder.configurator

import android.hardware.usb.*
import java.nio.ByteBuffer
import java.util.concurrent.TimeoutException

class UsbLink(manager: UsbManager, device: UsbDevice, descriptor: ByteArray) : Link {
    private val port = manager.openDevice(device) ?: error("Cannot open the USB keyboard.")
    private val reader = UsbRequest()
    private val writer = UsbRequest()
    private val input = ByteBuffer.allocateDirect(64)
    private val pending = java.util.ArrayDeque<ByteArray>()
    private var claimed: UsbInterface? = null

    init {
        try {
            for (i in 0 until device.interfaceCount) {
                val intf = device.getInterface(i)
                if (intf.interfaceClass != UsbConstants.USB_CLASS_HID || intf.interfaceSubclass != 0) continue
                val endpoints = (0 until intf.endpointCount).map { intf.getEndpoint(it) }
                    .filter { it.type == UsbConstants.USB_ENDPOINT_XFER_INT && it.maxPacketSize == 64 }
                val rx = endpoints.singleOrNull { it.direction == UsbConstants.USB_DIR_IN } ?: continue
                val tx = endpoints.singleOrNull { it.direction == UsbConstants.USB_DIR_OUT } ?: continue
                if (!port.claimInterface(intf, true)) continue
                claimed = intf
                val bytes = ByteArray(descriptor.size + 1)
                val n = port.controlTransfer(0x81, 6, 0x2200, intf.id, bytes, bytes.size, 1000)
                if (n == descriptor.size && bytes.copyOf(n).contentEquals(descriptor)) {
                    check(reader.initialize(port, rx) && writer.initialize(port, tx) && reader.queue(input))
                    break
                }
                port.releaseInterface(intf)
                claimed = null
            }
            check(claimed != null) { "No KeyHoarder USB configuration interface found." }
        } catch (e: Exception) {
            close()
            throw e
        }
    }

    private fun receive(): ByteArray {
        check(input.position() == 64) { "Incomplete USB report." }
        val data = ByteArray(64)
        input.flip()
        input.get(data)
        input.clear()
        check(reader.queue(input)) { "USB disconnected." }
        return data
    }

    override fun read(ms: Int): ByteArray? {
        pending.poll()?.let { return it }
        return try {
            check(port.requestWait(ms.toLong()) === reader) { "USB disconnected." }
            receive()
        } catch (_: TimeoutException) { null }
    }

    override fun write(data: ByteArray) {
        val output = ByteBuffer.wrap(data)
        check(writer.queue(output))
        while (true) {
            when (port.requestWait(2000)) {
                writer -> {
                    check(output.position() == data.size) { "Incomplete USB write." }
                    return
                }
                reader -> pending.add(receive())
                else -> error("USB disconnected.")
            }
        }
    }

    override fun close() {
        reader.cancel()
        reader.close()
        writer.close()
        claimed?.let { port.releaseInterface(it) }
        port.close()
    }
}
