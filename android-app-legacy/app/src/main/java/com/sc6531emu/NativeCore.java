package com.sc6531emu;

import java.nio.ByteBuffer;

/**
 * Exact JNI bridge matching the unmodified `libsc6531_android.so` exports
 * (`Java_com_sc6531emu_NativeCore_*`). Kept in package `com.sc6531emu` even though
 * the legacy APK applicationId is `com.sc6531emu.legacy`.
 */
public final class NativeCore {
    public static final int KEY_POWER = 0xFE;

    public static final int CHIP_SC6531E = 0;
    public static final int CHIP_SC6531BA = 1;

    public static final int MODE_STAGE1 = 0;
    public static final int MODE_STAGE2 = 1;

    public static final int LAYOUT_AUTO = 0;
    public static final int LAYOUT_128X160 = 1;
    public static final int LAYOUT_160X128 = 2;

    public static final int STAT_WIDTH = 0;
    public static final int STAT_HEIGHT = 1;
    public static final int STAT_FRAME_SEQ = 2;
    public static final int STAT_PIXEL_SEQ = 3;
    public static final int STAT_PC = 4;
    public static final int STAT_MIPS_X100 = 5;
    public static final int STAT_FPS_X100 = 6;
    public static final int STAT_CHIP = 7;
    public static final int STAT_KEY_CODE = 8;
    public static final int STAT_FLAGS = 9;
    public static final int STAT_AUTO_DPAD = 10;
    public static final int STAT_COUNT = 11;

    public static final long FLAG_BOOTED = 1L << 0;
    public static final long FLAG_PAUSED = 1L << 1;
    public static final long FLAG_HALTED = 1L << 2;
    public static final long FLAG_ERROR = 1L << 3;
    public static final long FLAG_PIXELS_UPDATED = 1L << 4;

    private static final boolean LOADED;
    private static final String LOAD_ERROR;

    static {
        boolean ok = false;
        String err = null;
        try {
            System.loadLibrary("sc6531_android");
            ok = true;
        } catch (Throwable t) {
            err = t.getClass().getSimpleName() + ": " + t.getMessage();
        }
        LOADED = ok;
        LOAD_ERROR = err;
    }

    private NativeCore() {}

    public static boolean isLoaded() {
        return LOADED;
    }

    public static String getLoadError() {
        return LOAD_ERROR;
    }

    public static native long nativeCreate();
    public static native void nativeDestroy(long handle);

    public static native boolean nativeBoot(
            long handle,
            String name,
            int mode,
            int chip,
            byte[] flashBytes,
            byte[] sdboot1Bytes,
            byte[] fpmenuBytes,
            String sdImagePath,
            long loadAddr,
            long entry,
            String keymapSpec,
            boolean realtimeSyst
    );

    public static native void nativeSetPaused(long handle, boolean paused);
    public static native boolean nativeReset(long handle);
    public static native void nativeSetPanelLayout(long handle, int layoutMode);
    public static native void nativeSetRawKey(long handle, int hwCode, boolean pressed);
    public static native void nativeReleaseAllKeys(long handle);

    public static native String nativeSetKeymap(long handle, String specOrContent, int chip);

    public static native boolean nativePullFrame(
            long handle,
            ByteBuffer pixelBuffer,
            long lastPixelSeq,
            long[] statsOut
    );

    public static native String nativeGetLastError(long handle);
    public static native String nativeGetBuiltInPresetsJson();
    public static native String nativeResolveKeymapJson(String specOrContent, int chip);
}
