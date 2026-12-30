package com.sc6531emu.legacy;

import android.util.SparseIntArray;
import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/**
 * Lightweight API 19+ keymap helper matching the main `android-app` preset list
 * and converting `sc_code` to hardware `(col << 4) | row`.
 */
final class KeymapUtil {
    private static final int[] DPAD_RING = new int[] { 0x04, 0x07, 0x05, 0x06 }; // UP, RIGHT, DOWN, LEFT

    static final class PresetInfo {
        final String id;
        final String displayName;

        PresetInfo(String id, String displayName) {
            this.id = id;
            this.displayName = displayName;
        }

        String label() {
            return id.toUpperCase(Locale.US) + " — " + displayName;
        }
    }

    private KeymapUtil() {}

    static List<PresetInfo> parsePresetList(String json) {
        List<PresetInfo> list = new ArrayList<PresetInfo>();
        if (json != null && !json.isEmpty()) {
            try {
                JSONArray arr = new JSONArray(json);
                for (int i = 0; i < arr.length(); i++) {
                    JSONObject entry = arr.getJSONObject(i);
                    String id = entry.optString("id", "").trim();
                    if (id.isEmpty()) continue;
                    JSONObject profile = entry.optJSONObject("profile");
                    String name = profile != null ? profile.optString("name", id) : id;
                    list.add(new PresetInfo(id, name));
                }
            } catch (Throwable ignored) {
            }
        }
        if (list.isEmpty()) {
            list.add(new PresetInfo("sc6531e", "SC6531E (itel i2163)"));
            list.add(new PresetInfo("ipro", "iPro (SC6531BA)"));
            list.add(new PresetInfo("mixx", "MIXX (SC6531BA)"));
        }
        return list;
    }

    static SparseIntArray parseScToHw(String json) {
        SparseIntArray map = new SparseIntArray();
        if (json == null || json.isEmpty()) {
            return map;
        }
        try {
            JSONObject root = new JSONObject(json);
            if (root.has("error")) {
                return map;
            }
            JSONArray cells = root.optJSONArray("cells");
            if (cells == null) {
                return map;
            }
            for (int r = 0; r < cells.length(); r++) {
                JSONArray rowArr = cells.optJSONArray(r);
                if (rowArr == null) continue;
                for (int c = 0; c < rowArr.length(); c++) {
                    JSONObject cell = rowArr.optJSONObject(c);
                    if (cell == null || cell.isNull("sc_code")) continue;
                    int sc = cell.optInt("sc_code", -1);
                    if (sc >= 0) {
                        int hw = ((c & 0x07) << 4) | (r & 0x07);
                        map.put(sc, hw);
                    }
                }
            }
        } catch (Throwable ignored) {
        }
        return map;
    }

    static int rotateDpadSc(int quarterTurns, int sc) {
        int q = quarterTurns & 3;
        if (q == 0) return sc;
        for (int i = 0; i < DPAD_RING.length; i++) {
            if (DPAD_RING[i] == sc) {
                return DPAD_RING[(i + 4 - q) & 3];
            }
        }
        return sc;
    }
}
