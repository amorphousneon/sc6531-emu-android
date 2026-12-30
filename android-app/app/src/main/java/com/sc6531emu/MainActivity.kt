package com.sc6531emu

import android.graphics.Bitmap
import android.graphics.Color as AndroidColor
import android.os.Bundle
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
import kotlinx.coroutines.delay
import java.io.File
import java.nio.ByteBuffer

class MainActivity : ComponentActivity() {
    private var nativeHandle: Long = 0L
    private lateinit var repo: ProfileRepository

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
        )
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
                var activeIndex by remember { mutableIntStateOf(savedActive) }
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
                    val flash = p.flashPath?.let { File(it) }?.takeIf { it.isFile }?.readBytes()
                    val sdboot = p.sdboot1Path?.let { File(it) }?.takeIf { it.isFile }?.readBytes()
                    val fpmenu = p.fpmenuPath?.let { File(it) }?.takeIf { it.isFile }?.readBytes()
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

                // ~60 Hz frame/telemetry pull loop.
                LaunchedEffect(nativeHandle) {
                    while (true) {
                        if (nativeHandle != 0L) {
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
                        }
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
                            activeIndex = idx
                            repo.save(activeIndex, profiles)
                        },
                        onUpdateProfile = { idx, updated ->
                            profiles = profiles.toMutableList().also { it[idx] = updated }
                            repo.save(activeIndex, profiles)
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
