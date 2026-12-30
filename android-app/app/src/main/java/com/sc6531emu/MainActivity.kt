package com.sc6531emu

import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Color as AndroidColor
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.nio.ByteBuffer
import java.util.UUID

class MainActivity : ComponentActivity() {
    private var nativeHandle: Long = 0L
    private lateinit var repo: ProfileRepository

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
        )
        applySystemUiForOrientation(resources.configuration.orientation)
        repo = ProfileRepository(this)
        nativeHandle = NativeCore.nativeCreate()

        val builtInPresets = KeymapData.parsePresetList(NativeCore.nativeGetBuiltInPresetsJson())
        val (savedActive, savedProfiles) = repo.load()
        val savedSplitRatio = repo.loadSplitRatio()

        // Reusable direct ByteBuffer sized for max QVGA 240×320 ARGB_8888 (307,200 bytes).
        val pixelBuffer = ByteBuffer.allocateDirect(240 * 320 * 4)
        val stats = LongArray(NativeCore.STAT_COUNT)

        setContent {
            Sc6531EmuTheme {
                var profiles by remember { mutableStateOf(savedProfiles) }
                var activeIndex by remember { mutableIntStateOf(savedActive.coerceIn(0, savedProfiles.lastIndex)) }
                var showMenu by remember { mutableStateOf(savedProfiles[savedActive].flashPath == null) }
                var wasRunningBeforeMenu by remember { mutableStateOf(false) }
                var splitRatio by remember { mutableFloatStateOf(savedSplitRatio) }
                var bitmap by remember { mutableStateOf<Bitmap?>(null) }
                var lastPixelSeq by remember { mutableLongStateOf(-1L) }
                var frameTick by remember { mutableLongStateOf(0L) }
                var activeKeymap by remember {
                    val p = savedProfiles[savedActive]
                    val spec = p.customKeymapContent ?: p.keymapSpec
                    val km = KeymapData.fromJson(NativeCore.nativeResolveKeymapJson(spec, p.chip))
                        ?: builtInPresets.first().second
                    mutableStateOf(km)
                }
                var jniError by remember { mutableStateOf<String?>(null) }
                var uiState by remember {
                    val p = savedProfiles[savedActive]
                    mutableStateOf(EmulatorUiState(profileName = p.name, chip = p.chip))
                }

                fun persistProfilesAsync(nextIndex: Int, nextProfiles: List<EmuProfile>) {
                    val snapshot = nextProfiles.toList()
                    lifecycleScope.launch(Dispatchers.IO) {
                        repo.save(nextIndex, snapshot)
                    }
                }

                fun openMenu() {
                    wasRunningBeforeMenu = uiState.booted && !uiState.paused
                    NativeCore.nativeReleaseAllKeys(nativeHandle)
                    if (uiState.booted) {
                        NativeCore.nativeSetPaused(nativeHandle, true)
                    }
                    showMenu = true
                }

                fun closeMenu(resumeIfWasRunning: Boolean = true) {
                    showMenu = false
                    if (resumeIfWasRunning && wasRunningBeforeMenu && uiState.booted) {
                        NativeCore.nativeSetPaused(nativeHandle, false)
                    }
                    wasRunningBeforeMenu = false
                }

                fun bootProfile(p: EmuProfile) {
                    lifecycleScope.launch {
                        val (flash, sdboot, fpmenu) = withContext(Dispatchers.IO) {
                            Triple(
                                p.flashPath?.let { File(it) }?.takeIf { it.isFile }?.readBytes(),
                                p.sdboot1Path?.let { File(it) }?.takeIf { it.isFile }?.readBytes(),
                                p.fpmenuPath?.let { File(it) }?.takeIf { it.isFile }?.readBytes(),
                            )
                        }
                        val spec = p.customKeymapContent ?: p.keymapSpec
                        val ok = NativeCore.nativeBoot(
                            handle = nativeHandle,
                            name = p.name,
                            mode = p.mode,
                            chip = p.chip,
                            flashBytes = flash,
                            sdboot1Bytes = sdboot,
                            fpmenuBytes = fpmenu,
                            sdImagePath = p.sdImagePath,
                            loadAddr = -1L,
                            entry = -1L,
                            keymapSpec = spec,
                            realtimeSyst = p.realtimeSyst,
                        )
                        if (ok) {
                            jniError = null
                            lastPixelSeq = -1L
                            wasRunningBeforeMenu = false
                            KeymapData.fromJson(NativeCore.nativeResolveKeymapJson(spec, p.chip))?.let {
                                activeKeymap = it
                            }
                            uiState = uiState.copy(
                                profileName = p.name,
                                chip = p.chip,
                                error = null,
                            )
                        } else {
                            // Do not overwrite active UI profile/keymap when nativeBoot rejects the request.
                            val err = NativeCore.nativeGetLastError(nativeHandle) ?: "Boot failed"
                            jniError = err
                            uiState = uiState.copy(error = err)
                        }
                    }
                }

                // ~60 Hz frame/telemetry pull loop — paused while MenuScreen is open so telemetry
                // updates NEVER trigger recompositions or frame jank inside the menu window.
                LaunchedEffect(nativeHandle, showMenu) {
                    if (showMenu || nativeHandle == 0L) return@LaunchedEffect
                    lastPixelSeq = -1L
                    while (true) {
                        val updated = NativeCore.nativePullFrame(nativeHandle, pixelBuffer, lastPixelSeq, stats)
                        val w = stats[NativeCore.STAT_WIDTH].toInt().coerceAtLeast(1)
                        val h = stats[NativeCore.STAT_HEIGHT].toInt().coerceAtLeast(1)
                        if (updated) {
                            lastPixelSeq = stats[NativeCore.STAT_PIXEL_SEQ]
                            val bmp = if (bitmap != null && bitmap!!.width == w && bitmap!!.height == h) {
                                bitmap!!
                            } else {
                                Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
                            }
                            pixelBuffer.rewind()
                            bmp.copyPixelsFromBuffer(pixelBuffer)
                            bitmap = bmp
                            frameTick++
                        }
                        val flags = stats[NativeCore.STAT_FLAGS]
                        uiState = uiState.copy(
                            fbWidth = w,
                            fbHeight = h,
                            pc = stats[NativeCore.STAT_PC],
                            mips = stats[NativeCore.STAT_MIPS_X100] / 100.0,
                            fps = stats[NativeCore.STAT_FPS_X100] / 100.0,
                            chip = stats[NativeCore.STAT_CHIP].toInt(),
                            activeKeyByte = stats[NativeCore.STAT_KEY_CODE].toInt(),
                            booted = (flags and NativeCore.FLAG_BOOTED) != 0L,
                            paused = (flags and NativeCore.FLAG_PAUSED) != 0L,
                            halted = (flags and NativeCore.FLAG_HALTED) != 0L,
                            autoDpadQuarters = stats[NativeCore.STAT_AUTO_DPAD].toInt(),
                            error = if ((flags and NativeCore.FLAG_ERROR) != 0L) {
                                NativeCore.nativeGetLastError(nativeHandle) ?: "Worker error"
                            } else {
                                jniError
                            },
                        )
                        delay(16L)
                    }
                }

                if (showMenu) {
                    MenuScreen(
                        profiles = profiles,
                        activeIndex = activeIndex,
                        builtInKeymaps = builtInPresets,
                        activeKeymap = activeKeymap,
                        repo = repo,
                        onSelectProfile = { idx ->
                            val clamped = idx.coerceIn(0, profiles.lastIndex)
                            activeIndex = clamped
                            uiState = uiState.copy(
                                profileName = profiles[clamped].name,
                                chip = profiles[clamped].chip,
                            )
                            persistProfilesAsync(clamped, profiles)
                        },
                        onUpdateProfile = { idx, updated ->
                            if (idx in profiles.indices) {
                                val next = profiles.toMutableList().also { it[idx] = updated }
                                profiles = next
                                if (idx == activeIndex) {
                                    uiState = uiState.copy(profileName = updated.name, chip = updated.chip)
                                }
                                persistProfilesAsync(activeIndex, next)
                            }
                        },
                        onCreateProfile = { name ->
                            val cur = profiles.getOrNull(activeIndex)
                            val created = EmuProfile(
                                id = UUID.randomUUID().toString(),
                                name = name.trim().ifBlank { "Custom Profile ${profiles.size + 1}" },
                                mode = cur?.mode ?: NativeCore.MODE_STAGE2,
                                chip = cur?.chip ?: NativeCore.CHIP_SC6531E,
                                keymapSpec = cur?.keymapSpec ?: "sc6531e",
                                customKeymapContent = cur?.customKeymapContent,
                                realtimeSyst = cur?.realtimeSyst ?: true,
                            )
                            val next = profiles + created
                            val nextIdx = next.lastIndex
                            profiles = next
                            activeIndex = nextIdx
                            uiState = uiState.copy(profileName = created.name, chip = created.chip)
                            persistProfilesAsync(nextIdx, next)
                        },
                        onDuplicateProfile = { idx ->
                            val src = profiles.getOrNull(idx) ?: return@MenuScreen
                            val dup = src.copy(
                                id = UUID.randomUUID().toString(),
                                name = "${src.name} (Copy)",
                            )
                            val next = profiles + dup
                            val nextIdx = next.lastIndex
                            profiles = next
                            activeIndex = nextIdx
                            uiState = uiState.copy(profileName = dup.name, chip = dup.chip)
                            persistProfilesAsync(nextIdx, next)
                        },
                        onDeleteProfile = { idx ->
                            if (profiles.size <= 1 || idx !in profiles.indices) return@MenuScreen
                            val next = profiles.toMutableList().also { it.removeAt(idx) }
                            val nextIdx = activeIndex.coerceAtMost(next.lastIndex)
                            profiles = next
                            activeIndex = nextIdx
                            uiState = uiState.copy(
                                profileName = next[nextIdx].name,
                                chip = next[nextIdx].chip,
                            )
                            persistProfilesAsync(nextIdx, next)
                        },
                        onImportFile = { slot, uri, onDone ->
                            val path = repo.importSafFile(uri, slot)
                            onDone(path)
                        },
                        onImportKeymap = { uri, onDone ->
                            onDone(repo.readSafText(uri))
                        },
                        onApplyKeymapLive = { specOrContent, chip ->
                            val resolved = NativeCore.nativeSetKeymap(nativeHandle, specOrContent, chip)
                            val parsed = KeymapData.fromJson(resolved)
                            if (parsed != null) {
                                activeKeymap = parsed
                                jniError = null
                                null
                            } else {
                                val err = runCatching {
                                    org.json.JSONObject(resolved).optString("error", "Invalid keymap")
                                }.getOrDefault("Invalid keymap")
                                jniError = err
                                uiState = uiState.copy(error = err)
                                err
                            }
                        },
                        onBootActive = {
                            bootProfile(profiles[activeIndex])
                        },
                        onClose = { closeMenu(resumeIfWasRunning = true) },
                    )
                } else {
                    EmulatorScreen(
                        state = uiState,
                        bitmap = bitmap,
                        frameTick = frameTick,
                        keymap = activeKeymap,
                        splitRatio = splitRatio,
                        onSplitRatioChange = { splitRatio = it },
                        onSplitRatioCommit = {
                            splitRatio = it
                            repo.saveSplitRatio(it)
                        },
                        onOpenSettings = { openMenu() },
                        onTogglePause = { NativeCore.nativeSetPaused(nativeHandle, !uiState.paused) },
                        onReset = { NativeCore.nativeReset(nativeHandle) },
                        onCycleRotate = {
                            NativeCore.nativeReleaseAllKeys(nativeHandle)
                            uiState = uiState.copy(screenQuarterTurns = (uiState.screenQuarterTurns + 1) and 3)
                        },
                        onToggleOrientation = {
                            NativeCore.nativeReleaseAllKeys(nativeHandle)
                            val currentlyLandscape =
                                resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE
                            val targetOrientation = if (currentlyLandscape) {
                                Configuration.ORIENTATION_PORTRAIT
                            } else {
                                Configuration.ORIENTATION_LANDSCAPE
                            }
                            applySystemUiForOrientation(targetOrientation)
                            requestedOrientation = if (currentlyLandscape) {
                                ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
                            } else {
                                ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
                            }
                        },
                        onCycleLayout = {
                            val next = (uiState.layoutMode + 1) % 3
                            NativeCore.nativeSetPanelLayout(nativeHandle, next)
                            uiState = uiState.copy(layoutMode = next)
                        },
                        onCycleDpadRot = {
                            NativeCore.nativeReleaseAllKeys(nativeHandle)
                            val next = when (val cur = uiState.dpadOverrideQuarters) {
                                null -> 0
                                3 -> null
                                else -> cur + 1
                            }
                            uiState = uiState.copy(dpadOverrideQuarters = next)
                        },
                        onToggleHaptics = {
                            uiState = uiState.copy(hapticsEnabled = !uiState.hapticsEnabled)
                        },
                        onRawKey = { hwCode, pressed ->
                            NativeCore.nativeSetRawKey(nativeHandle, hwCode, pressed)
                        },
                        onReleaseAll = {
                            NativeCore.nativeReleaseAllKeys(nativeHandle)
                        },
                    )
                }
            }
        }
        // Compose draws the single root background fill — drop the legacy window fill to avoid overdraw.
        window.setBackgroundDrawable(null)
    }

    private fun applySystemUiForOrientation(orientation: Int) {
        val isLandscape = orientation == Configuration.ORIENTATION_LANDSCAPE
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val lp = window.attributes
            val mode = if (isLandscape) {
                WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
            } else {
                WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_DEFAULT
            }
            if (lp.layoutInDisplayCutoutMode != mode) {
                lp.layoutInDisplayCutoutMode = mode
                window.attributes = lp
            }
        }
        val controller = WindowCompat.getInsetsController(window, window.decorView)
        controller.systemBarsBehavior =
            WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        if (isLandscape) {
            controller.hide(WindowInsetsCompat.Type.statusBars() or WindowInsetsCompat.Type.navigationBars())
        } else {
            controller.show(WindowInsetsCompat.Type.statusBars() or WindowInsetsCompat.Type.navigationBars())
        }
    }

    override fun onResume() {
        super.onResume()
        applySystemUiForOrientation(resources.configuration.orientation)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            applySystemUiForOrientation(resources.configuration.orientation)
        }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        applySystemUiForOrientation(newConfig.orientation)
    }

    override fun onPause() {
        super.onPause()
        if (nativeHandle != 0L) {
            NativeCore.nativeReleaseAllKeys(nativeHandle)
            NativeCore.nativeSetPaused(nativeHandle, true)
        }
    }

    override fun onDestroy() {
        if (nativeHandle != 0L) {
            NativeCore.nativeReleaseAllKeys(nativeHandle)
            NativeCore.nativeDestroy(nativeHandle)
            nativeHandle = 0L
        }
        super.onDestroy()
    }
}
