package com.sc6531emu.legacy;

import android.content.Context;
import android.graphics.Rect;
import android.graphics.drawable.Drawable;
import android.util.AttributeSet;
import android.util.SparseIntArray;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.LinearLayout;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Pure framework multi-touch keypad container using API 14+ `MotionEvent` pointer IDs.
 * Multiple `KeypadTouchLayout` instances (e.g. landscape left/right decks) can share
 * one [HeldKeyTracker] so simultaneous holds across columns never clobber each other.
 */
public class KeypadTouchLayout extends LinearLayout {
    public interface KeyListener {
        void onRawKey(int hwCode, boolean pressed);
    }

    public static final class HeldKeyTracker {
        private final Map<String, SparseIntArray> zonePointers = new HashMap<String, SparseIntArray>();
        private final Set<Integer> held = new HashSet<Integer>();
        private KeyListener listener;

        public void setListener(KeyListener listener) {
            this.listener = listener;
        }

        void setZoneState(String zone, SparseIntArray pointers) {
            zonePointers.put(zone, pointers);
            sync();
        }

        public void releaseAll() {
            zonePointers.clear();
            Set<Integer> prev = new HashSet<Integer>(held);
            held.clear();
            if (listener != null) {
                for (Integer code : prev) {
                    listener.onRawKey(code, false);
                }
            }
        }

        private void sync() {
            Set<Integer> active = new HashSet<Integer>();
            for (SparseIntArray arr : zonePointers.values()) {
                for (int i = 0; i < arr.size(); i++) {
                    active.add(arr.valueAt(i));
                }
            }
            if (listener != null) {
                List<Integer> toRelease = new ArrayList<Integer>();
                for (Integer code : held) {
                    if (!active.contains(code)) {
                        toRelease.add(code);
                    }
                }
                for (Integer code : toRelease) {
                    held.remove(code);
                    listener.onRawKey(code, false);
                }
                for (Integer code : active) {
                    if (held.add(code)) {
                        listener.onRawKey(code, true);
                    }
                }
            } else {
                held.clear();
                held.addAll(active);
            }
        }
    }

    private static final class KeyTarget {
        final View view;
        final String tagKind;
        final int rawCode;
        final Drawable normalBg;
        final Rect bounds = new Rect();
        boolean pressedVisual = false;

        KeyTarget(View view, String tagKind, int rawCode) {
            this.view = view;
            this.tagKind = tagKind;
            this.rawCode = rawCode;
            this.normalBg = view.getBackground();
        }
    }

    private final List<KeyTarget> targets = new ArrayList<KeyTarget>();
    private final int[] tmpLoc = new int[2];
    private final int[] selfLoc = new int[2];
    private final SparseIntArray activePointers = new SparseIntArray();
    private HeldKeyTracker tracker = new HeldKeyTracker();
    private SparseIntArray scToHw = new SparseIntArray();
    private int dpadQuarterTurns = 0;
    private String zoneId = "default";

    public KeypadTouchLayout(Context context) {
        this(context, null);
    }

    public KeypadTouchLayout(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public void configure(String zoneId, HeldKeyTracker tracker, SparseIntArray scToHw, int dpadQuarterTurns) {
        this.zoneId = zoneId;
        this.tracker = tracker;
        this.scToHw = scToHw != null ? scToHw : new SparseIntArray();
        this.dpadQuarterTurns = dpadQuarterTurns & 3;
        collectTargets();
    }

    public void setKeymap(SparseIntArray scToHw, int dpadQuarterTurns) {
        this.scToHw = scToHw != null ? scToHw : new SparseIntArray();
        this.dpadQuarterTurns = dpadQuarterTurns & 3;
    }

    @Override
    protected void onFinishInflate() {
        super.onFinishInflate();
        collectTargets();
    }

    private void collectTargets() {
        targets.clear();
        walk(this);
    }

    private void walk(View view) {
        Object tagObj = view.getTag();
        if (tagObj instanceof String) {
            String tag = (String) tagObj;
            int colon = tag.indexOf(':');
            if (colon > 0 && colon < tag.length() - 1) {
                String kind = tag.substring(0, colon);
                try {
                    int code = Integer.parseInt(tag.substring(colon + 1), 16);
                    targets.add(new KeyTarget(view, kind, code));
                } catch (NumberFormatException ignored) {
                }
            }
        }
        if (view instanceof ViewGroup) {
            ViewGroup vg = (ViewGroup) view;
            for (int i = 0; i < vg.getChildCount(); i++) {
                walk(vg.getChildAt(i));
            }
        }
    }

    private void refreshBounds() {
        getLocationOnScreen(selfLoc);
        for (KeyTarget t : targets) {
            t.view.getLocationOnScreen(tmpLoc);
            int l = tmpLoc[0] - selfLoc[0];
            int top = tmpLoc[1] - selfLoc[1];
            t.bounds.set(l, top, l + t.view.getWidth(), top + t.view.getHeight());
        }
    }

    private int resolveHw(KeyTarget t) {
        if ("pwr".equals(t.tagKind)) {
            return t.rawCode;
        }
        int sc = "dpad".equals(t.tagKind) ? KeymapUtil.rotateDpadSc(dpadQuarterTurns, t.rawCode) : t.rawCode;
        return scToHw.get(sc, -1);
    }

    private KeyTarget hitTest(float x, float y) {
        int ix = (int) x;
        int iy = (int) y;
        for (KeyTarget t : targets) {
            if (t.bounds.contains(ix, iy)) {
                return t;
            }
        }
        return null;
    }

    private void updateVisuals(Set<Integer> pressedHw) {
        for (KeyTarget t : targets) {
            int hw = resolveHw(t);
            boolean shouldPress = hw >= 0 && pressedHw.contains(hw);
            if (shouldPress != t.pressedVisual) {
                t.pressedVisual = shouldPress;
                if (shouldPress) {
                    t.view.setBackgroundResource(R.drawable.key_pressed);
                } else {
                    t.view.setBackgroundDrawable(t.normalBg);
                }
            }
        }
    }

    @Override
    public boolean onInterceptTouchEvent(MotionEvent ev) {
        return true;
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        int action = event.getActionMasked();
        if (action == MotionEvent.ACTION_DOWN) {
            refreshBounds();
        }

        if (action == MotionEvent.ACTION_CANCEL) {
            activePointers.clear();
            tracker.setZoneState(zoneId, new SparseIntArray());
            updateVisuals(new HashSet<Integer>());
            return true;
        }

        int upIndex = (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_POINTER_UP)
                ? event.getActionIndex()
                : -1;
        int upPointerId = upIndex >= 0 ? event.getPointerId(upIndex) : -1;

        activePointers.clear();
        Set<Integer> pressedHw = new HashSet<Integer>();
        int count = event.getPointerCount();
        for (int i = 0; i < count; i++) {
            int pid = event.getPointerId(i);
            if (pid == upPointerId) continue;
            KeyTarget hit = hitTest(event.getX(i), event.getY(i));
            if (hit != null) {
                int hw = resolveHw(hit);
                if (hw >= 0) {
                    activePointers.put(pid, hw);
                    pressedHw.add(hw);
                }
            }
        }

        SparseIntArray snapshot = new SparseIntArray();
        for (int i = 0; i < activePointers.size(); i++) {
            snapshot.put(activePointers.keyAt(i), activePointers.valueAt(i));
        }
        tracker.setZoneState(zoneId, snapshot);
        updateVisuals(pressedHw);
        return true;
    }
}
