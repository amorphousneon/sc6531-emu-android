package com.sc6531emu.legacy;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.util.AttributeSet;
import android.view.SurfaceHolder;
import android.view.SurfaceView;

import java.nio.ByteBuffer;

/**
 * Lightweight API 19+ SurfaceView blitter with crisp nearest-neighbor scaling.
 * Draws directly via `SurfaceHolder.lockCanvas()` and tracks a `dirty` flag so
 * frames are never lost if the surface is momentarily unavailable.
 */
public class EmuSurfaceView extends SurfaceView implements SurfaceHolder.Callback {
    private final Paint blitPaint = new Paint();
    private final Matrix matrix = new Matrix();
    private Bitmap frameBitmap;
    private int quarterTurns = 0;
    private boolean surfaceReady = false;
    private boolean frameDirty = false;

    public EmuSurfaceView(Context context) {
        this(context, null);
    }

    public EmuSurfaceView(Context context, AttributeSet attrs) {
        super(context, attrs);
        blitPaint.setFilterBitmap(false);
        blitPaint.setAntiAlias(false);
        blitPaint.setDither(false);
        getHolder().addCallback(this);
    }

    public void setQuarterTurns(int turns) {
        this.quarterTurns = turns & 3;
        frameDirty = true;
        drawFrame();
    }

    /**
     * Copy RGBA8888 pixels from [rgbaBuffer] into the backing [Bitmap] and blit immediately.
     * If `lockCanvas()` returns null or the surface is temporarily invalid, `frameDirty`
     * remains true so [redrawIfDirty] posts the frame on the next tick.
     */
    public void updatePixels(ByteBuffer rgbaBuffer, int width, int height) {
        if (rgbaBuffer == null || width <= 0 || height <= 0) return;
        int neededBytes = width * height * 4;
        if (neededBytes <= 0 || neededBytes > rgbaBuffer.capacity()) return;

        if (frameBitmap == null || frameBitmap.isRecycled()
                || frameBitmap.getWidth() != width || frameBitmap.getHeight() != height) {
            if (frameBitmap != null && !frameBitmap.isRecycled()) {
                frameBitmap.recycle();
            }
            frameBitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
        }

        try {
            rgbaBuffer.position(0);
            rgbaBuffer.limit(neededBytes);
            frameBitmap.copyPixelsFromBuffer(rgbaBuffer);
        } finally {
            rgbaBuffer.clear();
        }
        frameDirty = true;
        drawFrame();
    }

    public void redrawIfDirty() {
        if (frameDirty) {
            drawFrame();
        }
    }

    private void drawFrame() {
        SurfaceHolder holder = getHolder();
        if (holder == null || holder.getSurface() == null || !holder.getSurface().isValid()) {
            return;
        }
        Canvas canvas = null;
        boolean posted = false;
        try {
            canvas = holder.lockCanvas();
            if (canvas == null) {
                return;
            }
            canvas.drawColor(Color.BLACK);
            if (frameBitmap != null && !frameBitmap.isRecycled()) {
                int vw = canvas.getWidth();
                int vh = canvas.getHeight();
                int bw = frameBitmap.getWidth();
                int bh = frameBitmap.getHeight();
                boolean rotated = (quarterTurns & 1) != 0;
                float srcW = rotated ? bh : bw;
                float srcH = rotated ? bw : bh;
                float scale = Math.min(vw / srcW, vh / srcH);

                matrix.reset();
                matrix.postTranslate(-bw * 0.5f, -bh * 0.5f);
                matrix.postRotate(quarterTurns * 90f);
                matrix.postScale(scale, scale);
                matrix.postTranslate(vw * 0.5f, vh * 0.5f);
                canvas.drawBitmap(frameBitmap, matrix, blitPaint);
            }
            posted = true;
        } catch (Throwable ignored) {
            posted = false;
        } finally {
            if (canvas != null) {
                try {
                    holder.unlockCanvasAndPost(canvas);
                } catch (Throwable ignored) {
                    posted = false;
                }
            }
        }
        if (posted && surfaceReady) {
            frameDirty = false;
        }
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        surfaceReady = true;
        frameDirty = true;
        drawFrame();
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        surfaceReady = true;
        frameDirty = true;
        drawFrame();
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        surfaceReady = false;
    }

    public void release() {
        surfaceReady = false;
        frameDirty = false;
        if (frameBitmap != null) {
            if (!frameBitmap.isRecycled()) {
                frameBitmap.recycle();
            }
            frameBitmap = null;
        }
    }
}
