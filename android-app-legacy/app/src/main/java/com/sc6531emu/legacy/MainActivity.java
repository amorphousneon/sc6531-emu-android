package com.sc6531emu.legacy;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.app.ProgressDialog;
import android.content.ClipData;
import android.content.DialogInterface;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.database.Cursor;
import android.graphics.Color;
import android.graphics.Insets;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.OpenableColumns;
import android.text.InputType;
import android.util.SparseIntArray;
import android.view.DisplayCutout;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

import com.sc6531emu.NativeCore;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * Standalone pure-Java legacy Android shell (minSdk 19 KitKat, targetSdk 36) reusing
 * the existing `com.sc6531emu.NativeCore` JNI ABI with zero Compose/AndroidX deps.
 * Sized for 32-bit 7" tablets such as HP 7 VoiceTab (MT8382, 1 GB RAM).
 */
public class MainActivity extends Activity {
    private static final String PREFS = "sc6531_legacy_prefs";
    private static final int REQ_BASE = 4100;
    private static final int REQ_FLASH = REQ_BASE + 1;
    private static final int REQ_SDBOOT = REQ_BASE + 2;
    private static final int REQ_FPMAIN = REQ_BASE + 3;
    private static final int REQ_SDIMG = REQ_BASE + 4;
    private static final int REQ_KEYMAP = REQ_BASE + 5;
    private static final int REQ_SD_BUILD_ADD_FILES = REQ_BASE + 6;
    private static final int REQ_SD_BUILD_EXPORT = REQ_BASE + 7;
    private static final int REQ_SD_BUILD_OPEN_IMG = REQ_BASE + 8;
    private static final int REQ_SD_BUILD_EXTRACT_FILE = REQ_BASE + 9;
    private static final int REQ_STORAGE_PERM = 4200;

    private long nativeHandle = 0L;
    private SharedPreferences prefs;
    private ByteBuffer pixelBuffer;
    private final long[] stats = new long[NativeCore.STAT_COUNT];
    private long lastPixelSeq = -1L;

    private EmuSurfaceView surfaceView;
    private TextView tvStatus;
    private TextView tvTelemetry;
    private Button btnPause;
    private KeypadTouchLayout keypadMain;
    private final KeypadTouchLayout.HeldKeyTracker touchTracker = new KeypadTouchLayout.HeldKeyTracker();

    private final Handler uiHandler = new Handler(Looper.getMainLooper());
    private boolean activityResumed = false;
    private boolean pollingActive = false;
    private boolean menuOpen = false;
    private AlertDialog activeMenuDialog = null;
    private boolean booted = false;
    private boolean paused = false;
    private int screenQuarterTurns = 0;
    private int mode = NativeCore.MODE_STAGE2;
    private int chip = NativeCore.CHIP_SC6531E;
    private String keymapSpec = "sc6531e";
    private String customKeymapContent = null;
    private List<KeymapUtil.PresetInfo> builtInPresets = new ArrayList<KeymapUtil.PresetInfo>();
    private SparseIntArray scToHw = new SparseIntArray();

    private String flashPath;
    private String sdbootPath;
    private String fpmainPath;
    private String sdImagePath;
    private String lastError;

    // Pure-Java SD Image Builder staging state (lives in memory until built).
    private final List<LegacyFat32Builder.StagedEntry> sdStaged = new ArrayList<LegacyFat32Builder.StagedEntry>();
    private String sdCurrentDirId = null;
    private String sdImageName = "fpdoom_sd";
    private String sdVolumeLabel = "SC6531SD";
    private int sdSizeMiB = 64;
    private File pendingExportSource = null;
    private Uri pendingExtractUri = null;
    private String pendingExtractName = null;
    private boolean reopenSdBuilderOnResume = false;

    private final Runnable pollRunnable = new Runnable() {
        @Override
        public void run() {
            if (!pollingActive || !activityResumed) {
                pollingActive = false;
                return;
            }
            try {
                if (!menuOpen && nativeHandle != 0L && NativeCore.isLoaded()) {
                    boolean updated = NativeCore.nativePullFrame(nativeHandle, pixelBuffer, lastPixelSeq, stats);
                    int w = Math.max(1, (int) stats[NativeCore.STAT_WIDTH]);
                    int h = Math.max(1, (int) stats[NativeCore.STAT_HEIGHT]);
                    if (surfaceView != null) {
                        if (updated) {
                            lastPixelSeq = stats[NativeCore.STAT_PIXEL_SEQ];
                            surfaceView.updatePixels(pixelBuffer, w, h);
                        } else {
                            // Retry blitting if a previous frame hit a null/invalid surface canvas.
                            surfaceView.redrawIfDirty();
                        }
                    }
                    long flags = stats[NativeCore.STAT_FLAGS];
                    booted = (flags & NativeCore.FLAG_BOOTED) != 0L;
                    paused = (flags & NativeCore.FLAG_PAUSED) != 0L;
                    int autoDpad = (int) stats[NativeCore.STAT_AUTO_DPAD];
                    int effectiveDpad = (screenQuarterTurns + autoDpad) & 3;
                    applyDpadRotation(effectiveDpad);

                    if ((flags & NativeCore.FLAG_ERROR) != 0L) {
                        lastError = NativeCore.nativeGetLastError(nativeHandle);
                    }
                    updateStatusText();
                    double mips = stats[NativeCore.STAT_MIPS_X100] / 100.0;
                    double fps = stats[NativeCore.STAT_FPS_X100] / 100.0;
                    long pc = stats[NativeCore.STAT_PC];
                    int key = (int) stats[NativeCore.STAT_KEY_CODE];
                    tvTelemetry.setText(String.format(
                            Locale.US, "%.1f MIPS · %.0f FPS · PC %08X · K %02X", mips, fps, pc, key
                    ));
                }
            } catch (Throwable t) {
                lastError = t.getClass().getSimpleName() + ": " + t.getMessage();
            } finally {
                // Always reschedule while active so one null canvas or transient state never freezes rendering.
                if (pollingActive && activityResumed) {
                    uiHandler.postDelayed(this, 16L);
                } else {
                    pollingActive = false;
                }
            }
        }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        configureSystemBars();

        prefs = getSharedPreferences(PREFS, MODE_PRIVATE);
        mode = prefs.getInt("mode", NativeCore.MODE_STAGE2);
        chip = prefs.getInt("chip", NativeCore.CHIP_SC6531E);
        keymapSpec = prefs.getString("keymap", "sc6531e");
        customKeymapContent = prefs.getString("customKeymapContent", null);
        flashPath = prefs.getString("flashPath", null);
        sdbootPath = prefs.getString("sdbootPath", null);
        fpmainPath = prefs.getString("fpmainPath", null);
        sdImagePath = prefs.getString("sdImagePath", null);
        pixelBuffer = ByteBuffer.allocateDirect(240 * 320 * 4);

        touchTracker.setListener(new KeypadTouchLayout.KeyListener() {
            @Override
            public void onRawKey(int hwCode, boolean pressed) {
                if (nativeHandle != 0L && NativeCore.isLoaded()) {
                    NativeCore.nativeSetRawKey(nativeHandle, hwCode, pressed);
                }
            }
        });

        if (NativeCore.isLoaded()) {
            nativeHandle = NativeCore.nativeCreate();
            builtInPresets = KeymapUtil.parsePresetList(NativeCore.nativeGetBuiltInPresetsJson());
            String spec = (customKeymapContent != null && !customKeymapContent.isEmpty())
                    ? customKeymapContent : keymapSpec;
            String kmJson = NativeCore.nativeResolveKeymapJson(spec, chip);
            scToHw = KeymapUtil.parseScToHw(kmJson);
            if (scToHw.size() == 0) {
                keymapSpec = "sc6531e";
                customKeymapContent = null;
                scToHw = KeymapUtil.parseScToHw(NativeCore.nativeResolveKeymapJson("sc6531e", chip));
            }
        } else {
            builtInPresets = KeymapUtil.parsePresetList(null);
            lastError = "Native lib unavailable (" + Build.CPU_ABI + "): " + NativeCore.getLoadError();
        }

        bindLayout();
        applySystemUiForOrientation(getResources().getConfiguration().orientation);
    }

    @SuppressWarnings("deprecation")
    private void configureSystemBars() {
        if (Build.VERSION.SDK_INT >= 21) {
            Window w = getWindow();
            w.setStatusBarColor(Color.parseColor("#101318"));
            w.setNavigationBarColor(Color.parseColor("#101318"));
        }
    }

    @SuppressWarnings("deprecation")
    private void applySystemUiForOrientation(int orientation) {
        boolean isLandscape = orientation == Configuration.ORIENTATION_LANDSCAPE;
        Window window = getWindow();
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams lp = window.getAttributes();
            int cutoutMode = isLandscape
                    ? WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
                    : WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_DEFAULT;
            if (lp.layoutInDisplayCutoutMode != cutoutMode) {
                lp.layoutInDisplayCutoutMode = cutoutMode;
                window.setAttributes(lp);
            }
        }
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController controller = window.getInsetsController();
            if (controller != null) {
                controller.setSystemBarsBehavior(
                        WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                );
                if (isLandscape) {
                    controller.hide(WindowInsets.Type.statusBars() | WindowInsets.Type.navigationBars());
                } else {
                    controller.show(WindowInsets.Type.statusBars() | WindowInsets.Type.navigationBars());
                }
            }
        } else {
            View decor = window.getDecorView();
            if (isLandscape) {
                decor.setSystemUiVisibility(
                        View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                                | View.SYSTEM_UI_FLAG_FULLSCREEN
                                | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                                | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                                | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                                | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                );
            } else {
                decor.setSystemUiVisibility(View.SYSTEM_UI_FLAG_VISIBLE);
            }
        }
    }

    private void applySystemBarInsets(final View root) {
        if (root == null || Build.VERSION.SDK_INT < 20) {
            return;
        }
        root.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
            @Override
            @SuppressWarnings("deprecation")
            public WindowInsets onApplyWindowInsets(View v, WindowInsets insets) {
                boolean isLandscape = getResources().getConfiguration().orientation == Configuration.ORIENTATION_LANDSCAPE;
                int left = 0, top = 0, right = 0, bottom = 0;
                if (isLandscape) {
                    // System bars are hidden in sticky immersive landscape; pad horizontal cutouts only.
                    if (Build.VERSION.SDK_INT >= 30) {
                        Insets cut = insets.getInsets(WindowInsets.Type.displayCutout());
                        left = cut.left;
                        right = cut.right;
                    } else if (Build.VERSION.SDK_INT >= 28) {
                        DisplayCutout cut = insets.getDisplayCutout();
                        if (cut != null) {
                            left = cut.getSafeInsetLeft();
                            right = cut.getSafeInsetRight();
                        }
                    }
                } else if (Build.VERSION.SDK_INT >= 30) {
                    Insets sys = insets.getInsets(
                            WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout()
                    );
                    left = sys.left;
                    top = sys.top;
                    right = sys.right;
                    bottom = sys.bottom;
                } else {
                    left = insets.getSystemWindowInsetLeft();
                    top = insets.getSystemWindowInsetTop();
                    right = insets.getSystemWindowInsetRight();
                    bottom = insets.getSystemWindowInsetBottom();
                }
                v.setPadding(left, top, right, bottom);
                return insets;
            }
        });
        root.requestApplyInsets();
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            applySystemUiForOrientation(getResources().getConfiguration().orientation);
        }
    }

    @Override
    public void onConfigurationChanged(Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        touchTracker.releaseAll();
        if (nativeHandle != 0L) {
            NativeCore.nativeReleaseAllKeys(nativeHandle);
        }
        bindLayout();
        applySystemUiForOrientation(newConfig.orientation);
        if (activityResumed && !menuOpen) {
            restartPolling();
        }
    }

    private void bindLayout() {
        setContentView(R.layout.activity_main);
        View root = findViewById(R.id.root_container);
        applySystemBarInsets(root);

        surfaceView = (EmuSurfaceView) findViewById(R.id.emu_surface);
        tvStatus = (TextView) findViewById(R.id.tv_status);
        tvTelemetry = (TextView) findViewById(R.id.tv_telemetry);
        btnPause = (Button) findViewById(R.id.btn_pause);
        Button btnMenu = (Button) findViewById(R.id.btn_menu);
        Button btnRotate = (Button) findViewById(R.id.btn_rotate);
        Button btnOrient = (Button) findViewById(R.id.btn_orient);

        surfaceView.setQuarterTurns(screenQuarterTurns);
        lastPixelSeq = -1L;

        keypadMain = (KeypadTouchLayout) findViewById(R.id.keypad_main);
        if (keypadMain != null) {
            keypadMain.configure("main", touchTracker, scToHw, screenQuarterTurns);
        }

        btnMenu.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                openMenuDialog();
            }
        });
        btnPause.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                if (nativeHandle == 0L) return;
                paused = !paused;
                NativeCore.nativeSetPaused(nativeHandle, paused);
                updateStatusText();
            }
        });
        btnRotate.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                touchTracker.releaseAll();
                screenQuarterTurns = (screenQuarterTurns + 1) & 3;
                surfaceView.setQuarterTurns(screenQuarterTurns);
                applyDpadRotation(screenQuarterTurns);
            }
        });
        btnOrient.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                touchTracker.releaseAll();
                if (nativeHandle != 0L) {
                    NativeCore.nativeReleaseAllKeys(nativeHandle);
                }
                boolean isLand = getResources().getConfiguration().orientation == Configuration.ORIENTATION_LANDSCAPE;
                applySystemUiForOrientation(isLand ? Configuration.ORIENTATION_PORTRAIT : Configuration.ORIENTATION_LANDSCAPE);
                setRequestedOrientation(isLand
                        ? ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
                        : ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE);
            }
        });

        updateStatusText();
    }

    private void applyDpadRotation(int quarterTurns) {
        if (keypadMain != null) keypadMain.setKeymap(scToHw, quarterTurns);
    }

    private void updateStatusText() {
        String chipName = chip == NativeCore.CHIP_SC6531BA ? "6531BA" : "6531E";
        if (lastError != null) {
            tvStatus.setText(chipName + " · " + lastError);
        } else if (paused) {
            tvStatus.setText(chipName + " · Paused");
        } else if (booted) {
            tvStatus.setText(chipName + " · Running");
        } else {
            tvStatus.setText(chipName + " · Idle");
        }
        if (btnPause != null) {
            btnPause.setText(paused ? ">" : "||");
        }
    }

    private void openMenuDialog() {
        menuOpen = true;
        stopPolling();
        touchTracker.releaseAll();
        if (nativeHandle != 0L && booted) {
            NativeCore.nativeSetPaused(nativeHandle, true);
        }

        String[] items = new String[] {
                "Boot / Reboot",
                "Reset VM",
                "Mode: " + (mode == NativeCore.MODE_STAGE1 ? "Stage 1 (Bare Metal)" : "Stage 2 (MOCOR)"),
                "Chip: " + (chip == NativeCore.CHIP_SC6531BA ? "SC6531BA / DA" : "SC6531E"),
                "Keymap: " + keymapDisplayLabel(),
                "Pick flash_clean_4mb.bin (" + shortName(flashPath) + ")",
                "Pick sdboot1.bin (" + shortName(sdbootPath) + ")",
                "Pick fpmain.bin (" + shortName(fpmainPath) + ")",
                "Pick sd.img (" + shortName(sdImagePath) + ")",
                "SD Image Builder (FAT32)",
                "Browse app files dir",
        };

        final boolean[] subDialogOpened = new boolean[] { false };
        activeMenuDialog = new AlertDialog.Builder(this)
                .setTitle("SC6531 Legacy Menu")
                .setItems(items, new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        switch (which) {
                            case 0:
                                bootCurrent();
                                break;
                            case 1:
                                if (nativeHandle != 0L) {
                                    NativeCore.nativeReset(nativeHandle);
                                    lastPixelSeq = -1L;
                                    paused = false;
                                }
                                break;
                            case 2:
                                mode = (mode == NativeCore.MODE_STAGE1) ? NativeCore.MODE_STAGE2 : NativeCore.MODE_STAGE1;
                                prefs.edit().putInt("mode", mode).apply();
                                updateStatusText();
                                break;
                            case 3:
                                chip = (chip == NativeCore.CHIP_SC6531E) ? NativeCore.CHIP_SC6531BA : NativeCore.CHIP_SC6531E;
                                prefs.edit().putInt("chip", chip).apply();
                                reloadKeymap();
                                updateStatusText();
                                break;
                            case 4:
                                subDialogOpened[0] = true;
                                openKeymapSelectorDialog();
                                break;
                            case 5:
                                launchFilePicker(REQ_FLASH, "flash_clean_4mb.bin", false);
                                break;
                            case 6:
                                launchFilePicker(REQ_SDBOOT, "sdboot1.bin", false);
                                break;
                            case 7:
                                launchFilePicker(REQ_FPMAIN, "fpmain.bin", false);
                                break;
                            case 8:
                                launchFilePicker(REQ_SDIMG, "sd.img", false);
                                break;
                            case 9:
                                subDialogOpened[0] = true;
                                openSdBuilderDialog();
                                break;
                            case 10:
                                subDialogOpened[0] = true;
                                openExternalDirBrowser();
                                break;
                            default:
                                break;
                        }
                    }
                })
                .setNegativeButton("Close", null)
                .setOnDismissListener(new DialogInterface.OnDismissListener() {
                    @Override
                    public void onDismiss(DialogInterface dialog) {
                        activeMenuDialog = null;
                        if (!subDialogOpened[0]) {
                            resumeAfterMenu();
                        }
                    }
                })
                .show();
    }

    private void resumeAfterMenu() {
        menuOpen = false;
        applySystemUiForOrientation(getResources().getConfiguration().orientation);
        if (nativeHandle != 0L && booted && !paused) {
            NativeCore.nativeSetPaused(nativeHandle, false);
        }
        lastPixelSeq = -1L;
        if (activityResumed) {
            restartPolling();
        }
    }

    /* ------------------------------------------------------------------ */
    /* Keymap Selector Dialog (built-in presets + custom JSON/TOML files) */
    /* ------------------------------------------------------------------ */

    private String keymapDisplayLabel() {
        for (KeymapUtil.PresetInfo p : builtInPresets) {
            if (p.id.equalsIgnoreCase(keymapSpec) && customKeymapContent == null) {
                return p.id.toUpperCase(Locale.US);
            }
        }
        return keymapSpec;
    }

    private File keymapsDir() {
        File dir = new File(getFilesDir(), "keymaps");
        if (!dir.exists()) dir.mkdirs();
        return dir;
    }

    private List<File> listCustomKeymapFiles() {
        File[] raw = keymapsDir().listFiles();
        List<File> out = new ArrayList<File>();
        if (raw == null) return out;
        for (File f : raw) {
            if (f.isFile()) {
                String n = f.getName().toLowerCase(Locale.US);
                if (n.endsWith(".json") || n.endsWith(".toml")) {
                    out.add(f);
                }
            }
        }
        Collections.sort(out, new Comparator<File>() {
            @Override
            public int compare(File a, File b) {
                return a.getName().compareToIgnoreCase(b.getName());
            }
        });
        return out;
    }

    private void openKeymapSelectorDialog() {
        final List<KeymapUtil.PresetInfo> presets = builtInPresets;
        final List<File> customs = listCustomKeymapFiles();
        final List<String> labels = new ArrayList<String>();
        final List<String> ids = new ArrayList<String>();
        final List<Boolean> isCustom = new ArrayList<Boolean>();
        int checked = 0;

        for (KeymapUtil.PresetInfo p : presets) {
            if (customKeymapContent == null && p.id.equalsIgnoreCase(keymapSpec)) {
                checked = labels.size();
            }
            labels.add(p.label());
            ids.add(p.id);
            isCustom.add(false);
        }
        for (File f : customs) {
            if (f.getName().equals(keymapSpec)) {
                checked = labels.size();
            }
            labels.add("Custom: " + f.getName());
            ids.add(f.getName());
            isCustom.add(true);
        }

        final int[] picked = new int[] { checked };
        activeMenuDialog = new AlertDialog.Builder(this)
                .setTitle("Select Keymap")
                .setSingleChoiceItems(labels.toArray(new String[0]), checked, new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        picked[0] = which;
                    }
                })
                .setPositiveButton("Apply", new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        int idx = picked[0];
                        if (idx < 0 || idx >= ids.size()) return;
                        if (isCustom.get(idx)) {
                            File target = new File(keymapsDir(), ids.get(idx));
                            byte[] raw = readFileOrNull(target.getAbsolutePath());
                            if (raw != null) {
                                String text = new String(raw);
                                applyKeymapLive(ids.get(idx), text);
                            } else {
                                Toast.makeText(MainActivity.this, "Cannot read " + ids.get(idx), Toast.LENGTH_SHORT).show();
                            }
                        } else {
                            applyKeymapLive(ids.get(idx), null);
                        }
                    }
                })
                .setNeutralButton("Import JSON/TOML", new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        launchFilePicker(REQ_KEYMAP, "keymap.json", false);
                    }
                })
                .setNegativeButton("Cancel", null)
                .setOnDismissListener(new DialogInterface.OnDismissListener() {
                    @Override
                    public void onDismiss(DialogInterface dialog) {
                        activeMenuDialog = null;
                        resumeAfterMenu();
                    }
                })
                .show();
    }

    private void applyKeymapLive(String specId, String customRaw) {
        String arg = (customRaw != null && !customRaw.isEmpty()) ? customRaw : specId;
        if (nativeHandle != 0L && NativeCore.isLoaded()) {
            String resolved = NativeCore.nativeSetKeymap(nativeHandle, arg, chip);
            SparseIntArray parsed = KeymapUtil.parseScToHw(resolved);
            if (parsed.size() == 0) {
                Toast.makeText(this, "Invalid keymap: " + specId, Toast.LENGTH_LONG).show();
                return;
            }
            scToHw = parsed;
            applyDpadRotation(screenQuarterTurns);
        }
        keymapSpec = specId;
        customKeymapContent = customRaw;
        SharedPreferences.Editor ed = prefs.edit().putString("keymap", keymapSpec);
        if (customRaw != null) {
            ed.putString("customKeymapContent", customRaw);
        } else {
            ed.remove("customKeymapContent");
        }
        ed.apply();
        Toast.makeText(this, "Applied keymap: " + specId, Toast.LENGTH_SHORT).show();
    }

    private void reloadKeymap() {
        if (nativeHandle == 0L || !NativeCore.isLoaded()) return;
        String arg = (customKeymapContent != null && !customKeymapContent.isEmpty())
                ? customKeymapContent : keymapSpec;
        String resolved = NativeCore.nativeSetKeymap(nativeHandle, arg, chip);
        SparseIntArray parsed = KeymapUtil.parseScToHw(resolved);
        if (parsed.size() > 0) {
            scToHw = parsed;
            applyDpadRotation(screenQuarterTurns);
        }
    }

    /* ------------------------------------------------------------------ */
    /* Pure-Java Legacy SD Image Builder (MBR + FAT32, API 19+)           */
    /* ------------------------------------------------------------------ */

    private File sdImagesDir() {
        File dir = getExternalFilesDir("sd_images");
        if (dir == null) dir = new File(getFilesDir(), "sd_images");
        if (!dir.exists()) dir.mkdirs();
        return dir;
    }

    private String currentSdBreadcrumb() {
        Map<String, LegacyFat32Builder.StagedEntry> byId = new HashMap<String, LegacyFat32Builder.StagedEntry>();
        for (LegacyFat32Builder.StagedEntry e : sdStaged) byId.put(e.id, e);
        List<String> parts = new ArrayList<String>();
        String cur = sdCurrentDirId;
        while (cur != null) {
            LegacyFat32Builder.StagedEntry d = byId.get(cur);
            if (d == null) break;
            parts.add(0, d.name);
            cur = d.parentId;
        }
        StringBuilder sb = new StringBuilder("/");
        for (String p : parts) sb.append(p).append("/");
        return sb.toString();
    }

    private List<LegacyFat32Builder.StagedEntry> visibleSdEntries() {
        List<LegacyFat32Builder.StagedEntry> out = new ArrayList<LegacyFat32Builder.StagedEntry>();
        for (LegacyFat32Builder.StagedEntry e : sdStaged) {
            if ((sdCurrentDirId == null && e.parentId == null)
                    || (sdCurrentDirId != null && sdCurrentDirId.equals(e.parentId))) {
                out.add(e);
            }
        }
        Collections.sort(out, new Comparator<LegacyFat32Builder.StagedEntry>() {
            @Override
            public int compare(LegacyFat32Builder.StagedEntry a, LegacyFat32Builder.StagedEntry b) {
                if (a.isDirectory != b.isDirectory) return a.isDirectory ? -1 : 1;
                return a.name.compareToIgnoreCase(b.name);
            }
        });
        return out;
    }

    private void openSdBuilderDialog() {
        menuOpen = true;
        stopPolling();
        final List<LegacyFat32Builder.StagedEntry> visible = visibleSdEntries();
        long totalBytes = 0L;
        int fileCount = 0;
        for (LegacyFat32Builder.StagedEntry e : sdStaged) {
            if (!e.isDirectory) {
                totalBytes += e.sizeBytes;
                fileCount++;
            }
        }

        final List<String> rows = new ArrayList<String>();
        rows.add("Open Existing .img...");
        rows.add("Add files (SAF)...");
        rows.add("New folder...");
        rows.add("Image settings (" + sdImageName + ".img, " + sdSizeMiB + " MB)");
        rows.add("Build & attach as sd.img (" + fileCount + " files, " + formatBytes(totalBytes) + ")");
        rows.add("Build & export via SAF...");
        rows.add("New / Clear staged list");
        if (sdCurrentDirId != null) {
            rows.add(".. (Up folder)");
        }
        final int entryStartIdx = rows.size();
        for (LegacyFat32Builder.StagedEntry e : visible) {
            rows.add((e.isDirectory ? "[DIR] " : "") + e.name
                    + (e.isDirectory ? "" : " (" + formatBytes(e.sizeBytes) + ")"));
        }

        final boolean[] stayInSubDialog = new boolean[] { false };
        activeMenuDialog = new AlertDialog.Builder(this)
                .setTitle("SD Builder · " + currentSdBreadcrumb())
                .setItems(rows.toArray(new String[0]), new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        if (which == 0) {
                            stayInSubDialog[0] = true;
                            openExistingImgChooser();
                        } else if (which == 1) {
                            reopenSdBuilderOnResume = true;
                            launchFilePicker(REQ_SD_BUILD_ADD_FILES, "SD files", true);
                        } else if (which == 2) {
                            stayInSubDialog[0] = true;
                            promptNewSdFolder();
                        } else if (which == 3) {
                            stayInSubDialog[0] = true;
                            promptSdSettings();
                        } else if (which == 4) {
                            stayInSubDialog[0] = true;
                            startSdBuild(false);
                        } else if (which == 5) {
                            stayInSubDialog[0] = true;
                            startSdBuild(true);
                        } else if (which == 6) {
                            sdStaged.clear();
                            sdCurrentDirId = null;
                            LegacyFat32Builder.deleteRecursive(new File(getCacheDir(), "sd_unpack"));
                            stayInSubDialog[0] = true;
                            openSdBuilderDialog();
                        } else if (sdCurrentDirId != null && which == 7) {
                            for (LegacyFat32Builder.StagedEntry e : sdStaged) {
                                if (sdCurrentDirId.equals(e.id)) {
                                    sdCurrentDirId = e.parentId;
                                    break;
                                }
                            }
                            stayInSubDialog[0] = true;
                            openSdBuilderDialog();
                        } else {
                            int idx = which - entryStartIdx;
                            if (idx >= 0 && idx < visible.size()) {
                                stayInSubDialog[0] = true;
                                openSdEntryActions(visible.get(idx));
                            }
                        }
                    }
                })
                .setNegativeButton("Done", null)
                .setOnDismissListener(new DialogInterface.OnDismissListener() {
                    @Override
                    public void onDismiss(DialogInterface dialog) {
                        activeMenuDialog = null;
                        if (!stayInSubDialog[0]) {
                            resumeAfterMenu();
                        }
                    }
                })
                .show();
    }

    private void promptNewSdFolder() {
        final EditText input = new EditText(this);
        input.setHint("e.g. fpbin");
        input.setSingleLine(true);
        activeMenuDialog = new AlertDialog.Builder(this)
                .setTitle("New Folder")
                .setView(input)
                .setPositiveButton("Create", new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        String raw = input.getText().toString().trim();
                        String err = LegacyFat32Builder.validateName(raw);
                        if (err != null) {
                            Toast.makeText(MainActivity.this, err, Toast.LENGTH_SHORT).show();
                        } else {
                            sdStaged.add(new LegacyFat32Builder.StagedEntry(raw, true, sdCurrentDirId, null, 0L));
                        }
                        openSdBuilderDialog();
                    }
                })
                .setNegativeButton("Cancel", new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        openSdBuilderDialog();
                    }
                })
                .show();
    }

    private void promptSdSettings() {
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        int pad = (int) (16 * getResources().getDisplayMetrics().density);
        layout.setPadding(pad, pad / 2, pad, 0);

        final EditText nameInput = new EditText(this);
        nameInput.setHint("Image name (without .img)");
        nameInput.setText(sdImageName);
        nameInput.setSingleLine(true);
        layout.addView(nameInput);

        final EditText volInput = new EditText(this);
        volInput.setHint("Volume label (max 11 chars)");
        volInput.setText(sdVolumeLabel);
        volInput.setSingleLine(true);
        layout.addView(volInput);

        final EditText sizeInput = new EditText(this);
        sizeInput.setHint("Size in MB (32-2048)");
        sizeInput.setInputType(InputType.TYPE_CLASS_NUMBER);
        sizeInput.setText(String.valueOf(sdSizeMiB));
        sizeInput.setSingleLine(true);
        layout.addView(sizeInput);

        activeMenuDialog = new AlertDialog.Builder(this)
                .setTitle("SD Image Settings (MBR + FAT32)")
                .setView(layout)
                .setPositiveButton("Save", new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        String n = nameInput.getText().toString().trim().replaceAll("[^a-zA-Z0-9._-]", "_");
                        if (!n.isEmpty()) {
                            sdImageName = n.endsWith(".img") ? n.substring(0, n.length() - 4) : n;
                        }
                        String v = volInput.getText().toString().trim();
                        if (!v.isEmpty()) sdVolumeLabel = v;
                        try {
                            int sz = Integer.parseInt(sizeInput.getText().toString().trim());
                            sdSizeMiB = Math.max(32, Math.min(2048, sz));
                        } catch (NumberFormatException ignored) {
                        }
                        openSdBuilderDialog();
                    }
                })
                .setNegativeButton("Cancel", new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        openSdBuilderDialog();
                    }
                })
                .show();
    }

    private void openExistingImgChooser() {
        final File[] localImgs = sdImagesDir().listFiles();
        final List<File> found = new ArrayList<File>();
        if (localImgs != null) {
            Arrays.sort(localImgs);
            for (File f : localImgs) {
                if (f.isFile() && f.getName().toLowerCase(Locale.US).endsWith(".img")) {
                    found.add(f);
                }
            }
        }
        final List<String> opts = new ArrayList<String>();
        opts.add("Pick .img via SAF...");
        for (File f : found) {
            opts.add(f.getName() + " (" + formatBytes(f.length()) + ")");
        }
        activeMenuDialog = new AlertDialog.Builder(this)
                .setTitle("Open Existing .img")
                .setItems(opts.toArray(new String[0]), new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        if (which == 0) {
                            reopenSdBuilderOnResume = true;
                            launchFilePicker(REQ_SD_BUILD_OPEN_IMG, "sd.img", false);
                        } else {
                            File target = found.get(which - 1);
                            unpackExistingImgAsync(target, target.getName(), false);
                        }
                    }
                })
                .setNegativeButton("Back", new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        openSdBuilderDialog();
                    }
                })
                .show();
    }

    @SuppressWarnings("deprecation")
    private void unpackExistingImgAsync(final File imgFile, final String displayName, final boolean deleteSrcAfter) {
        final File extractDir = new File(getCacheDir(), "sd_unpack");
        final ProgressDialog pd = new ProgressDialog(this);
        pd.setTitle("Opening " + displayName);
        pd.setMessage("Reading FAT32 table...");
        pd.setIndeterminate(false);
        pd.setMax(100);
        pd.setProgressStyle(ProgressDialog.STYLE_HORIZONTAL);
        pd.setCancelable(false);
        pd.show();

        new Thread(new Runnable() {
            @Override
            public void run() {
                try {
                    final LegacyFat32Builder.UnpackedImage unpacked = LegacyFat32Builder.unpackImage(
                            imgFile,
                            extractDir,
                            new LegacyFat32Builder.ProgressCallback() {
                                @Override
                                public void onProgress(final String stage, final int percent) {
                                    runOnUiThread(new Runnable() {
                                        @Override
                                        public void run() {
                                            if (pd.isShowing()) {
                                                pd.setMessage(stage);
                                                pd.setProgress(percent);
                                            }
                                        }
                                    });
                                }
                            }
                    );
                    if (deleteSrcAfter) imgFile.delete();
                    runOnUiThread(new Runnable() {
                        @Override
                        public void run() {
                            if (pd.isShowing()) pd.dismiss();
                            sdStaged.clear();
                            sdStaged.addAll(unpacked.entries);
                            sdCurrentDirId = null;
                            String base = displayName;
                            if (base.toLowerCase(Locale.US).endsWith(".img")) {
                                base = base.substring(0, base.length() - 4);
                            }
                            if (!base.isEmpty()) sdImageName = base;
                            sdVolumeLabel = unpacked.volumeLabel;
                            sdSizeMiB = unpacked.sizeMiB;
                            int files = 0;
                            for (LegacyFat32Builder.StagedEntry e : unpacked.entries) {
                                if (!e.isDirectory) files++;
                            }
                            Toast.makeText(MainActivity.this,
                                    "Opened " + displayName + " (" + (unpacked.isMbr ? "MBR" : "Superfloppy")
                                            + " FAT32, " + unpacked.sizeMiB + " MiB, " + files + " files)",
                                    Toast.LENGTH_LONG).show();
                            openSdBuilderDialog();
                        }
                    });
                } catch (final Throwable t) {
                    if (deleteSrcAfter) imgFile.delete();
                    runOnUiThread(new Runnable() {
                        @Override
                        public void run() {
                            if (pd.isShowing()) pd.dismiss();
                            Toast.makeText(MainActivity.this, "Open .img failed: " + t.getMessage(), Toast.LENGTH_LONG).show();
                            openSdBuilderDialog();
                        }
                    });
                }
            }
        }).start();
    }

    private void openSdEntryActions(final LegacyFat32Builder.StagedEntry entry) {
        final List<String> opts = new ArrayList<String>();
        if (entry.isDirectory) opts.add("Open folder");
        if (!entry.isDirectory && entry.sourceUri != null) opts.add("Extract / Save File...");
        opts.add("Rename");
        opts.add("Delete");
        activeMenuDialog = new AlertDialog.Builder(this)
                .setTitle(entry.name)
                .setItems(opts.toArray(new String[0]), new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        String chosen = opts.get(which);
                        if ("Open folder".equals(chosen)) {
                            sdCurrentDirId = entry.id;
                            openSdBuilderDialog();
                        } else if ("Extract / Save File...".equals(chosen)) {
                            pendingExtractUri = entry.sourceUri;
                            pendingExtractName = entry.name;
                            Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                            intent.addCategory(Intent.CATEGORY_OPENABLE);
                            intent.setType("application/octet-stream");
                            intent.putExtra(Intent.EXTRA_TITLE, entry.name);
                            startActivityForResult(intent, REQ_SD_BUILD_EXTRACT_FILE);
                        } else if ("Rename".equals(chosen)) {
                            final EditText input = new EditText(MainActivity.this);
                            input.setText(entry.name);
                            input.setSingleLine(true);
                            new AlertDialog.Builder(MainActivity.this)
                                    .setTitle("Rename")
                                    .setView(input)
                                    .setPositiveButton("Save", new DialogInterface.OnClickListener() {
                                        @Override
                                        public void onClick(DialogInterface d, int w) {
                                            String raw = input.getText().toString().trim();
                                            String err = LegacyFat32Builder.validateName(raw);
                                            if (err != null) {
                                                Toast.makeText(MainActivity.this, err, Toast.LENGTH_SHORT).show();
                                            } else {
                                                entry.name = raw;
                                            }
                                            openSdBuilderDialog();
                                        }
                                    })
                                    .setNegativeButton("Cancel", new DialogInterface.OnClickListener() {
                                        @Override
                                        public void onClick(DialogInterface d, int w) {
                                            openSdBuilderDialog();
                                        }
                                    })
                                    .show();
                        } else if ("Delete".equals(chosen)) {
                            removeStagedRecursive(entry.id);
                            if (entry.id.equals(sdCurrentDirId)) {
                                sdCurrentDirId = entry.parentId;
                            }
                            openSdBuilderDialog();
                        }
                    }
                })
                .setNegativeButton("Back", new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        openSdBuilderDialog();
                    }
                })
                .show();
    }

    private void removeStagedRecursive(String rootId) {
        List<String> removeIds = new ArrayList<String>();
        removeIds.add(rootId);
        boolean changed = true;
        while (changed) {
            changed = false;
            for (LegacyFat32Builder.StagedEntry e : sdStaged) {
                if (e.parentId != null && removeIds.contains(e.parentId) && !removeIds.contains(e.id)) {
                    removeIds.add(e.id);
                    changed = true;
                }
            }
        }
        for (int i = sdStaged.size() - 1; i >= 0; i--) {
            if (removeIds.contains(sdStaged.get(i).id)) {
                sdStaged.remove(i);
            }
        }
    }

    @SuppressWarnings("deprecation")
    private void startSdBuild(final boolean exportAfter) {
        final String fileName = sdImageName.endsWith(".img") ? sdImageName : (sdImageName + ".img");
        final File outFile = new File(sdImagesDir(), fileName);
        final List<LegacyFat32Builder.StagedEntry> snapshot = new ArrayList<LegacyFat32Builder.StagedEntry>(sdStaged);
        final int size = sdSizeMiB;
        final String vol = sdVolumeLabel;

        final ProgressDialog pd = new ProgressDialog(this);
        pd.setTitle("Building " + fileName);
        pd.setMessage("Preparing...");
        pd.setIndeterminate(false);
        pd.setMax(100);
        pd.setProgressStyle(ProgressDialog.STYLE_HORIZONTAL);
        pd.setCancelable(false);
        pd.show();

        new Thread(new Runnable() {
            @Override
            public void run() {
                try {
                    LegacyFat32Builder.buildImage(
                            MainActivity.this,
                            outFile,
                            size,
                            vol,
                            snapshot,
                            new LegacyFat32Builder.ProgressCallback() {
                                @Override
                                public void onProgress(final String stage, final int percent) {
                                    runOnUiThread(new Runnable() {
                                        @Override
                                        public void run() {
                                            if (pd.isShowing()) {
                                                pd.setMessage(stage);
                                                pd.setProgress(percent);
                                            }
                                        }
                                    });
                                }
                            }
                    );
                    runOnUiThread(new Runnable() {
                        @Override
                        public void run() {
                            if (pd.isShowing()) pd.dismiss();
                            sdImagePath = outFile.getAbsolutePath();
                            prefs.edit().putString("sdImagePath", sdImagePath).apply();
                            Toast.makeText(MainActivity.this,
                                    "Built & attached: " + outFile.getName() + " (" + formatBytes(outFile.length()) + ")",
                                    Toast.LENGTH_LONG).show();
                            if (exportAfter) {
                                pendingExportSource = outFile;
                                Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                                intent.addCategory(Intent.CATEGORY_OPENABLE);
                                intent.setType("application/octet-stream");
                                intent.putExtra(Intent.EXTRA_TITLE, fileName);
                                startActivityForResult(intent, REQ_SD_BUILD_EXPORT);
                            } else {
                                resumeAfterMenu();
                            }
                        }
                    });
                } catch (final Throwable t) {
                    runOnUiThread(new Runnable() {
                        @Override
                        public void run() {
                            if (pd.isShowing()) pd.dismiss();
                            Toast.makeText(MainActivity.this, "SD build failed: " + t.getMessage(), Toast.LENGTH_LONG).show();
                            resumeAfterMenu();
                        }
                    });
                }
            }
        }).start();
    }

    /* ------------------------------------------------------------------ */
    /* SAF File Pickers & External App Dir Browser                        */
    /* ------------------------------------------------------------------ */

    private void launchFilePicker(int reqCode, String hintName, boolean allowMultiple) {
        if (Build.VERSION.SDK_INT >= 23 && Build.VERSION.SDK_INT < 29) {
            if (checkSelfPermission(Manifest.permission.READ_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[] { Manifest.permission.READ_EXTERNAL_STORAGE }, REQ_STORAGE_PERM);
                return;
            }
        }
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("*/*");
        if (allowMultiple) {
            intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
        }
        try {
            startActivityForResult(intent, reqCode);
        } catch (Throwable t) {
            Toast.makeText(this, "No document picker found for " + hintName + ", opening app dir", Toast.LENGTH_SHORT).show();
            openExternalDirBrowser();
        }
    }

    private void openExternalDirBrowser() {
        File dir = getExternalFilesDir(null);
        if (dir == null) dir = getFilesDir();
        if (!dir.exists()) dir.mkdirs();
        File[] files = dir.listFiles();
        if (files == null || files.length == 0) {
            Toast.makeText(this, "Copy ROMs into: " + dir.getAbsolutePath(), Toast.LENGTH_LONG).show();
            resumeAfterMenu();
            return;
        }
        Arrays.sort(files);
        final List<File> list = new ArrayList<File>();
        List<String> names = new ArrayList<String>();
        for (File f : files) {
            if (f.isFile()) {
                list.add(f);
                names.add(f.getName());
            }
        }
        if (list.isEmpty()) {
            Toast.makeText(this, "No files in: " + dir.getAbsolutePath(), Toast.LENGTH_LONG).show();
            resumeAfterMenu();
            return;
        }
        activeMenuDialog = new AlertDialog.Builder(this)
                .setTitle("Select File")
                .setItems(names.toArray(new String[0]), new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        File picked = list.get(which);
                        assignByName(picked.getName(), picked.getAbsolutePath());
                    }
                })
                .setOnDismissListener(new DialogInterface.OnDismissListener() {
                    @Override
                    public void onDismiss(DialogInterface dialog) {
                        activeMenuDialog = null;
                        resumeAfterMenu();
                    }
                })
                .show();
    }

    private void assignByName(String name, String path) {
        String lower = name.toLowerCase(Locale.US);
        if (lower.endsWith(".img")) {
            sdImagePath = path;
            prefs.edit().putString("sdImagePath", path).apply();
        } else if (lower.contains("sdboot")) {
            sdbootPath = path;
            prefs.edit().putString("sdbootPath", path).apply();
        } else if (lower.contains("fpmenu") || lower.contains("fpmain") || lower.contains("fpdoom")) {
            fpmainPath = path;
            prefs.edit().putString("fpmainPath", path).apply();
        } else {
            flashPath = path;
            prefs.edit().putString("flashPath", path).apply();
        }
        Toast.makeText(this, "Selected " + name, Toast.LENGTH_SHORT).show();
    }

    @Override
    protected void onActivityResult(final int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (resultCode != RESULT_OK || data == null) {
            if ((requestCode == REQ_SD_BUILD_ADD_FILES || requestCode == REQ_SD_BUILD_OPEN_IMG) && reopenSdBuilderOnResume) {
                reopenSdBuilderOnResume = false;
                openSdBuilderDialog();
            }
            return;
        }

        if (requestCode == REQ_SD_BUILD_OPEN_IMG) {
            reopenSdBuilderOnResume = false;
            final Uri imgUri = data.getData();
            if (imgUri == null) {
                openSdBuilderDialog();
                return;
            }
            final String disp = resolveDisplayName(imgUri, "sd.img");
            final File tmpSrc = new File(getCacheDir(), "sd_open_src.img");
            new Thread(new Runnable() {
                @Override
                public void run() {
                    try {
                        InputStream in = getContentResolver().openInputStream(imgUri);
                        if (in == null) throw new IllegalStateException("Cannot open .img");
                        FileOutputStream out = new FileOutputStream(tmpSrc);
                        try {
                            byte[] buf = new byte[32 * 1024];
                            int n;
                            while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
                        } finally {
                            in.close();
                            out.close();
                        }
                        runOnUiThread(new Runnable() {
                            @Override
                            public void run() {
                                unpackExistingImgAsync(tmpSrc, disp, true);
                            }
                        });
                    } catch (final Throwable t) {
                        tmpSrc.delete();
                        runOnUiThread(new Runnable() {
                            @Override
                            public void run() {
                                Toast.makeText(MainActivity.this, "Cannot read .img: " + t.getMessage(), Toast.LENGTH_LONG).show();
                                openSdBuilderDialog();
                            }
                        });
                    }
                }
            }).start();
            return;
        }

        if (requestCode == REQ_SD_BUILD_EXTRACT_FILE) {
            final Uri dest = data.getData();
            final Uri srcUri = pendingExtractUri;
            final String srcName = pendingExtractName != null ? pendingExtractName : "file.bin";
            pendingExtractUri = null;
            pendingExtractName = null;
            if (dest != null && srcUri != null) {
                new Thread(new Runnable() {
                    @Override
                    public void run() {
                        try {
                            InputStream in = getContentResolver().openInputStream(srcUri);
                            if (in == null) throw new IllegalStateException("Cannot read staged file");
                            OutputStream out = getContentResolver().openOutputStream(dest);
                            if (out == null) {
                                in.close();
                                throw new IllegalStateException("Cannot open destination");
                            }
                            try {
                                byte[] buf = new byte[32 * 1024];
                                int n;
                                while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
                            } finally {
                                in.close();
                                out.close();
                            }
                            runOnUiThread(new Runnable() {
                                @Override
                                public void run() {
                                    Toast.makeText(MainActivity.this, "Extracted " + srcName, Toast.LENGTH_SHORT).show();
                                    openSdBuilderDialog();
                                }
                            });
                        } catch (final Throwable t) {
                            runOnUiThread(new Runnable() {
                                @Override
                                public void run() {
                                    Toast.makeText(MainActivity.this, "Extract failed: " + t.getMessage(), Toast.LENGTH_LONG).show();
                                    openSdBuilderDialog();
                                }
                            });
                        }
                    }
                }).start();
            } else {
                openSdBuilderDialog();
            }
            return;
        }

        if (requestCode == REQ_SD_BUILD_ADD_FILES) {
            final List<Uri> picked = new ArrayList<Uri>();
            ClipData clip = data.getClipData();
            if (clip != null) {
                for (int i = 0; i < clip.getItemCount(); i++) {
                    Uri u = clip.getItemAt(i).getUri();
                    if (u != null) picked.add(u);
                }
            } else if (data.getData() != null) {
                picked.add(data.getData());
            }
            for (Uri u : picked) {
                String name = resolveDisplayName(u, "file.bin").replaceAll("[\\\\/:*?\"<>|]", "_");
                long sz = resolveFileSize(u);
                sdStaged.add(new LegacyFat32Builder.StagedEntry(name, false, sdCurrentDirId, u, sz));
            }
            Toast.makeText(this, "Staged " + picked.size() + " file(s)", Toast.LENGTH_SHORT).show();
            reopenSdBuilderOnResume = false;
            openSdBuilderDialog();
            return;
        }

        if (requestCode == REQ_SD_BUILD_EXPORT) {
            final Uri dest = data.getData();
            final File src = pendingExportSource;
            pendingExportSource = null;
            if (dest != null && src != null && src.isFile()) {
                new Thread(new Runnable() {
                    @Override
                    public void run() {
                        try {
                            OutputStream out = getContentResolver().openOutputStream(dest);
                            if (out == null) throw new IllegalStateException("Cannot open export target");
                            try {
                                LegacyFat32Builder.copyToStream(src, out);
                            } finally {
                                out.close();
                            }
                            runOnUiThread(new Runnable() {
                                @Override
                                public void run() {
                                    Toast.makeText(MainActivity.this, "Exported " + src.getName(), Toast.LENGTH_SHORT).show();
                                    resumeAfterMenu();
                                }
                            });
                        } catch (final Throwable t) {
                            runOnUiThread(new Runnable() {
                                @Override
                                public void run() {
                                    Toast.makeText(MainActivity.this, "Export failed: " + t.getMessage(), Toast.LENGTH_LONG).show();
                                    resumeAfterMenu();
                                }
                            });
                        }
                    }
                }).start();
            } else {
                resumeAfterMenu();
            }
            return;
        }

        final Uri uri = data.getData();
        if (uri == null) return;

        if (requestCode == REQ_KEYMAP) {
            new Thread(new Runnable() {
                @Override
                public void run() {
                    try {
                        String display = resolveDisplayName(uri, "custom_keymap.json")
                                .replaceAll("[^a-zA-Z0-9._-]", "_");
                        InputStream in = getContentResolver().openInputStream(uri);
                        if (in == null) throw new IllegalStateException("Cannot open keymap");
                        ByteArrayOutputStream bos = new ByteArrayOutputStream();
                        try {
                            byte[] buf = new byte[4096];
                            int n;
                            while ((n = in.read(buf)) > 0) bos.write(buf, 0, n);
                        } finally {
                            in.close();
                        }
                        final String text = bos.toString("UTF-8");
                        File dest = new File(keymapsDir(), display);
                        FileOutputStream out = new FileOutputStream(dest);
                        try { out.write(bos.toByteArray()); } finally { out.close(); }
                        final String fname = dest.getName();
                        runOnUiThread(new Runnable() {
                            @Override
                            public void run() {
                                applyKeymapLive(fname, text);
                                resumeAfterMenu();
                            }
                        });
                    } catch (final Throwable t) {
                        runOnUiThread(new Runnable() {
                            @Override
                            public void run() {
                                Toast.makeText(MainActivity.this, "Keymap import failed: " + t.getMessage(), Toast.LENGTH_LONG).show();
                                resumeAfterMenu();
                            }
                        });
                    }
                }
            }).start();
            return;
        }

        new Thread(new Runnable() {
            @Override
            public void run() {
                try {
                    final String copied = copyUriToInternal(uri, reqPrefix(requestCode));
                    runOnUiThread(new Runnable() {
                        @Override
                        public void run() {
                            switch (requestCode) {
                                case REQ_FLASH:
                                    flashPath = copied;
                                    prefs.edit().putString("flashPath", copied).apply();
                                    break;
                                case REQ_SDBOOT:
                                    sdbootPath = copied;
                                    prefs.edit().putString("sdbootPath", copied).apply();
                                    break;
                                case REQ_FPMAIN:
                                    fpmainPath = copied;
                                    prefs.edit().putString("fpmainPath", copied).apply();
                                    break;
                                case REQ_SDIMG:
                                    sdImagePath = copied;
                                    prefs.edit().putString("sdImagePath", copied).apply();
                                    break;
                                default:
                                    break;
                            }
                            Toast.makeText(MainActivity.this, "Loaded " + new File(copied).getName(), Toast.LENGTH_SHORT).show();
                            resumeAfterMenu();
                        }
                    });
                } catch (final Throwable t) {
                    runOnUiThread(new Runnable() {
                        @Override
                        public void run() {
                            Toast.makeText(MainActivity.this, "Import failed: " + t.getMessage(), Toast.LENGTH_LONG).show();
                            resumeAfterMenu();
                        }
                    });
                }
            }
        }).start();
    }

    private String reqPrefix(int reqCode) {
        switch (reqCode) {
            case REQ_FLASH: return "flash";
            case REQ_SDBOOT: return "sdboot1";
            case REQ_FPMAIN: return "fpmain";
            case REQ_SDIMG: return "sd";
            default: return "rom";
        }
    }

    private String resolveDisplayName(Uri uri, String fallback) {
        Cursor c = null;
        try {
            c = getContentResolver().query(uri, new String[] { OpenableColumns.DISPLAY_NAME }, null, null, null);
            if (c != null && c.moveToFirst() && !c.isNull(0)) {
                String s = c.getString(0);
                if (s != null && !s.isEmpty()) return s;
            }
        } catch (Throwable ignored) {
        } finally {
            if (c != null) c.close();
        }
        return fallback;
    }

    private long resolveFileSize(Uri uri) {
        Cursor c = null;
        try {
            c = getContentResolver().query(uri, new String[] { OpenableColumns.SIZE }, null, null, null);
            if (c != null && c.moveToFirst() && !c.isNull(0)) {
                return Math.max(0L, c.getLong(0));
            }
        } catch (Throwable ignored) {
        } finally {
            if (c != null) c.close();
        }
        return 0L;
    }

    private String copyUriToInternal(Uri uri, String prefix) throws Exception {
        String display = resolveDisplayName(uri, prefix + ".bin");
        String safe = display.replaceAll("[^a-zA-Z0-9._-]", "_");
        File dir = new File(getFilesDir(), "roms");
        if (!dir.exists()) dir.mkdirs();
        File dest = new File(dir, prefix + "_" + safe);
        InputStream in = getContentResolver().openInputStream(uri);
        if (in == null) throw new IllegalStateException("Cannot open selected file");
        FileOutputStream out = new FileOutputStream(dest);
        try {
            byte[] buf = new byte[16384];
            int n;
            while ((n = in.read(buf)) > 0) {
                out.write(buf, 0, n);
            }
        } finally {
            in.close();
            out.close();
        }
        return dest.getAbsolutePath();
    }

    private void bootCurrent() {
        if (nativeHandle == 0L || !NativeCore.isLoaded()) {
            Toast.makeText(this, lastError != null ? lastError : "Native core not loaded", Toast.LENGTH_LONG).show();
            return;
        }
        new Thread(new Runnable() {
            @Override
            public void run() {
                final byte[] flash = readFileOrNull(flashPath);
                final byte[] sdboot = readFileOrNull(sdbootPath);
                final byte[] fpmain = readFileOrNull(fpmainPath);
                final String kmArg = (customKeymapContent != null && !customKeymapContent.isEmpty())
                        ? customKeymapContent : keymapSpec;
                final boolean ok = NativeCore.nativeBoot(
                        nativeHandle,
                        mode == NativeCore.MODE_STAGE1 ? "Legacy Stage 1" : "Legacy Stage 2",
                        mode,
                        chip,
                        flash,
                        sdboot,
                        fpmain,
                        sdImagePath,
                        -1L,
                        -1L,
                        kmArg,
                        true
                );
                final String err = ok ? null : NativeCore.nativeGetLastError(nativeHandle);
                runOnUiThread(new Runnable() {
                    @Override
                    public void run() {
                        lastError = err;
                        if (ok) {
                            lastPixelSeq = -1L;
                            paused = false;
                            booted = true;
                            menuOpen = false;
                            if (activityResumed) {
                                restartPolling();
                            }
                        }
                        updateStatusText();
                    }
                });
            }
        }).start();
    }

    private static byte[] readFileOrNull(String path) {
        if (path == null) return null;
        File f = new File(path);
        if (!f.isFile()) return null;
        FileInputStream in = null;
        try {
            in = new FileInputStream(f);
            ByteArrayOutputStream out = new ByteArrayOutputStream((int) Math.min(f.length(), 16 * 1024 * 1024));
            byte[] buf = new byte[16384];
            int n;
            while ((n = in.read(buf)) > 0) {
                out.write(buf, 0, n);
            }
            return out.toByteArray();
        } catch (Throwable ignored) {
            return null;
        } finally {
            if (in != null) {
                try { in.close(); } catch (Throwable ignored) {}
            }
        }
    }

    private static String shortName(String path) {
        return path == null ? "unset" : new File(path).getName();
    }

    private static String formatBytes(long bytes) {
        if (bytes >= 1024L * 1024L) {
            return String.format(Locale.US, "%.1f MiB", bytes / (1024.0 * 1024.0));
        }
        if (bytes >= 1024L) {
            return String.format(Locale.US, "%.1f KiB", bytes / 1024.0);
        }
        return bytes + " B";
    }

    private void restartPolling() {
        uiHandler.removeCallbacks(pollRunnable);
        pollingActive = true;
        uiHandler.post(pollRunnable);
    }

    private void stopPolling() {
        pollingActive = false;
        uiHandler.removeCallbacks(pollRunnable);
    }

    @Override
    protected void onResume() {
        super.onResume();
        applySystemUiForOrientation(getResources().getConfiguration().orientation);
        activityResumed = true;
        if (activeMenuDialog == null || !activeMenuDialog.isShowing()) {
            menuOpen = false;
        }
        lastPixelSeq = -1L;
        restartPolling();
    }

    @Override
    protected void onPause() {
        activityResumed = false;
        super.onPause();
        stopPolling();
        touchTracker.releaseAll();
        if (nativeHandle != 0L) {
            NativeCore.nativeReleaseAllKeys(nativeHandle);
            NativeCore.nativeSetPaused(nativeHandle, true);
        }
    }

    @Override
    protected void onDestroy() {
        activityResumed = false;
        stopPolling();
        if (activeMenuDialog != null && activeMenuDialog.isShowing()) {
            activeMenuDialog.dismiss();
            activeMenuDialog = null;
        }
        touchTracker.releaseAll();
        if (surfaceView != null) {
            surfaceView.release();
        }
        if (nativeHandle != 0L) {
            NativeCore.nativeReleaseAllKeys(nativeHandle);
            NativeCore.nativeDestroy(nativeHandle);
            nativeHandle = 0L;
        }
        super.onDestroy();
    }
}
