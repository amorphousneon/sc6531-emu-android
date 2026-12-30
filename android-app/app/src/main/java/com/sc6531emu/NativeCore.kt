package com.sc6531emu

import java.nio.ByteBuffer

/**
 * Direct JNI bridge to `libsc6531_android.so` (zero GUI deps, headless Rust worker).
 */
object NativeCore {
    const val KEY_POWER: Int = 0xFE

    const val CHIP_SC6531E: Int = 0
    const val CHIP_SC6531BA: Int = 1

    const val MODE_STAGE1: Int = 0
    const val MODE_STAGE2: Int = 1

    const val LAYOUT_AUTO: Int = 0
    const val LAYOUT_128X160: Int = 1
    const val LAYOUT_160X128: Int = 2

    const val STAT_WIDTH: Int = 0
    const val STAT_HEIGHT: Int = 1
    const val STAT_FRAME_SEQ: Int = 2
    const val STAT_PIXEL_SEQ: Int = 3
    const val STAT_PC: Int = 4
    const val STAT_MIPS_X100: Int = 5
    const val STAT_FPS_X100: Int = 6
    const val STAT_CHIP: Int = 7
    const val STAT_KEY_CODE: Int = 8
    const val STAT_FLAGS: Int = 9
    const val STAT_AUTO_DPAD: Int = 10
    const val STAT_COUNT: Int = 11

    const val FLAG_BOOTED: Long = 1L shl 0
    const val FLAG_PAUSED: Long = 1L shl 1
    const val FLAG_HALTED: Long = 1L shl 2
    const val FLAG_ERROR: Long = 1L shl 3
    const val FLAG_PIXELS_UPDATED: Long = 1L shl 4

    init {
        System.loadLibrary("sc6531_android")
    }

    external fun nativeCreate(): Long
    external fun nativeDestroy(handle: Long)

    external fun nativeBoot(
        handle: Long,
        name: String,
        mode: Int,
        chip: Int,
        flashBytes: ByteArray?,
        sdboot1Bytes: ByteArray?,
        fpmenuBytes: ByteArray?,
        sdImagePath: String?,
        loadAddr: Long,
        entry: Long,
        keymapSpec: String?,
        realtimeSyst: Boolean,
    ): Boolean

    external fun nativeSetPaused(handle: Long, paused: Boolean)
    external fun nativeReset(handle: Long): Boolean
    external fun nativeSetPanelLayout(handle: Long, layoutMode: Int)
    external fun nativeSetRawKey(handle: Long, hwCode: Int, pressed: Boolean)
    external fun nativeReleaseAllKeys(handle: Long)

    /** Live hot-reload; returns resolved `KeymapProfile` JSON or `{"error": "..."}`. */
    external fun nativeSetKeymap(handle: Long, specOrContent: String, chip: Int): String

    /** Copies RGBA8888 pixels into [pixelBuffer] when `pixel_seq != lastPixelSeq`. */
    external fun nativePullFrame(
        handle: Long,
        pixelBuffer: ByteBuffer,
        lastPixelSeq: Long,
        statsOut: LongArray,
    ): Boolean

    external fun nativeGetLastError(handle: Long): String?
    external fun nativeGetBuiltInPresetsJson(): String
    external fun nativeResolveKeymapJson(specOrContent: String, chip: Int): String
}
