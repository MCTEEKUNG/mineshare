package com.mineshare.mobile

import android.system.Os
import android.system.OsConstants
import android.util.Log
import java.io.FileDescriptor
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Virtual HID mouse backed by Linux `/dev/uhid` (accessible from UID 2000 / shell via group `uhid`).
 * Android's InputReader/PointerController treats this as a real hardware mouse, rendering the
 * native system cursor above Quick Panel (NotificationShade), lockscreen, and all apps without
 * any overlay window or FLAG_WINDOW_IS_OBSCURED side effects.
 */
class UhidMouse {
    companion object {
        private const val TAG = "MineShareUhid"
        private const val UHID_PATH = "/dev/uhid"
        private const val UHID_DESTROY = 1
        private const val UHID_CREATE2 = 11
        private const val UHID_INPUT2 = 12
        private const val UHID_EVENT_SIZE = 4376
        private const val BUS_VIRTUAL: Short = 0x06

        // 7-byte report: [buttons:1][dx:2 LE][dy:2 LE][vWheel:1][hWheel:1]
        private val REPORT_DESCRIPTOR = byteArrayOf(
            0x05, 0x01,                         // Usage Page (Generic Desktop)
            0x09, 0x02,                         // Usage (Mouse)
            0xA1.toByte(), 0x01,                // Collection (Application)
            0x09, 0x01,                         //   Usage (Pointer)
            0xA1.toByte(), 0x00,                //   Collection (Physical)
            // 5 Buttons + 3 padding bits (byte 0)
            0x05, 0x09,                         //     Usage Page (Button)
            0x19, 0x01,                         //     Usage Minimum (1)
            0x29, 0x05,                         //     Usage Maximum (5)
            0x15, 0x00,                         //     Logical Minimum (0)
            0x25, 0x01,                         //     Logical Maximum (1)
            0x95.toByte(), 0x05,                //     Report Count (5)
            0x75, 0x01,                         //     Report Size (1)
            0x81.toByte(), 0x02,                //     Input (Data, Variable, Absolute)
            0x95.toByte(), 0x01,                //     Report Count (1)
            0x75, 0x03,                         //     Report Size (3)
            0x81.toByte(), 0x01,                //     Input (Constant)
            // Relative X, Y as 16-bit signed (bytes 1..4)
            0x05, 0x01,                         //     Usage Page (Generic Desktop)
            0x09, 0x30,                         //     Usage (X)
            0x09, 0x31,                         //     Usage (Y)
            0x16, 0x01, 0x80.toByte(),          //     Logical Minimum (-32767)
            0x26, 0xFF.toByte(), 0x7F,          //     Logical Maximum (32767)
            0x75, 0x10,                         //     Report Size (16)
            0x95.toByte(), 0x02,                //     Report Count (2)
            0x81.toByte(), 0x06,                //     Input (Data, Variable, Relative)
            // Vertical wheel (byte 5)
            0x09, 0x38,                         //     Usage (Wheel)
            0x15, 0x81.toByte(),                //     Logical Minimum (-127)
            0x25, 0x7F,                         //     Logical Maximum (127)
            0x75, 0x08,                         //     Report Size (8)
            0x95.toByte(), 0x01,                //     Report Count (1)
            0x81.toByte(), 0x06,                //     Input (Data, Variable, Relative)
            // Horizontal wheel AC Pan (byte 6)
            0x05, 0x0C,                         //     Usage Page (Consumer)
            0x0A, 0x38, 0x02,                   //     Usage (AC Pan)
            0x15, 0x81.toByte(),                //     Logical Minimum (-127)
            0x25, 0x7F,                         //     Logical Maximum (127)
            0x75, 0x08,                         //     Report Size (8)
            0x95.toByte(), 0x01,                //     Report Count (1)
            0x81.toByte(), 0x06,                //     Input (Data, Variable, Relative)
            0xC0.toByte(),                      //   End Collection
            0xC0.toByte(),                      // End Collection
        )

        fun isAvailable(): Boolean = runCatching {
            val fd = Os.open(UHID_PATH, OsConstants.O_RDWR or OsConstants.O_NONBLOCK, 0)
            Os.close(fd)
            true
        }.getOrDefault(false)
    }

    private var fd: FileDescriptor? = null
    private var buttonMask: Int = 0
    private val inputEvent = ByteArray(4 + 2 + 7)
    private val inputBuf = ByteBuffer.wrap(inputEvent).order(ByteOrder.LITTLE_ENDIAN)

    @Synchronized
    fun open(): Boolean {
        if (fd != null) return true
        return runCatching {
            val handle = Os.open(UHID_PATH, OsConstants.O_RDWR or OsConstants.O_NONBLOCK, 0)
            val create = ByteArray(UHID_EVENT_SIZE)
            val buf = ByteBuffer.wrap(create).order(ByteOrder.LITTLE_ENDIAN)
            buf.putInt(0, UHID_CREATE2)
            val nameBytes = "MineShare Virtual Mouse".toByteArray(Charsets.UTF_8)
            System.arraycopy(nameBytes, 0, create, 4, nameBytes.size)
            val uniqBytes = "mineshare-uhid-mouse".toByteArray(Charsets.UTF_8)
            System.arraycopy(uniqBytes, 0, create, 196, uniqBytes.size)
            buf.putShort(260, REPORT_DESCRIPTOR.size.toShort())
            buf.putShort(262, BUS_VIRTUAL)
            buf.putInt(264, 0x18D1) // vendor
            buf.putInt(268, 0x4EE1) // product
            buf.putInt(272, 1)      // version
            buf.putInt(276, 0)      // country
            System.arraycopy(REPORT_DESCRIPTOR, 0, create, 280, REPORT_DESCRIPTOR.size)
            Os.write(handle, create, 0, create.size)
            fd = handle
            buttonMask = 0
            Log.i(TAG, "UHID virtual mouse created")
            true
        }.onFailure {
            Log.w(TAG, "Failed to create UHID mouse: ${it.message}")
            close()
        }.getOrDefault(false)
    }

    @Synchronized
    fun sendReport(buttons: Int, dx: Int, dy: Int, vWheel: Int, hWheel: Int): Boolean {
        val handle = fd ?: if (open()) fd else null
        if (handle == null) return false
        buttonMask = buttons
        inputBuf.putInt(0, UHID_INPUT2)
        inputBuf.putShort(4, 7.toShort())
        inputBuf.put(6, (buttons and 0x1F).toByte())
        inputBuf.putShort(7, dx.coerceIn(-32767, 32767).toShort())
        inputBuf.putShort(9, dy.coerceIn(-32767, 32767).toShort())
        inputBuf.put(11, vWheel.coerceIn(-127, 127).toByte())
        inputBuf.put(12, hWheel.coerceIn(-127, 127).toByte())
        return runCatching {
            Os.write(handle, inputEvent, 0, inputEvent.size)
            true
        }.onFailure {
            Log.w(TAG, "UHID write failed: ${it.message}")
            close()
        }.getOrDefault(false)
    }

    @Synchronized
    fun move(dx: Int, dy: Int): Boolean = sendReport(buttonMask, dx, dy, 0, 0)

    @Synchronized
    fun setButtons(buttons: Int): Boolean = sendReport(buttons, 0, 0, 0, 0)

    @Synchronized
    fun scroll(vWheel: Int, hWheel: Int): Boolean = sendReport(buttonMask, 0, 0, vWheel, hWheel)

    @Synchronized
    fun close() {
        val handle = fd ?: return
        fd = null
        buttonMask = 0
        runCatching {
            val destroy = ByteArray(4)
            ByteBuffer.wrap(destroy).order(ByteOrder.LITTLE_ENDIAN).putInt(0, UHID_DESTROY)
            Os.write(handle, destroy, 0, destroy.size)
        }
        runCatching { Os.close(handle) }
        Log.i(TAG, "UHID virtual mouse destroyed")
    }
}
