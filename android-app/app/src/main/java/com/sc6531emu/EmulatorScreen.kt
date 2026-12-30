package com.sc6531emu

import android.content.res.Configuration
import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.displayCutoutPadding
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.RotateRight
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.StayCurrentLandscape
import androidx.compose.material.icons.filled.StayCurrentPortrait
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@androidx.compose.runtime.Immutable
data class EmulatorUiState(
    val profileName: String = "No profile loaded",
    val chip: Int = NativeCore.CHIP_SC6531E,
    val fbWidth: Int = 128,
    val fbHeight: Int = 160,
    val pc: Long = 0,
    val mips: Double = 0.0,
    val fps: Double = 0.0,
    val activeKeyByte: Int = 0x08,
    val booted: Boolean = false,
    val paused: Boolean = false,
    val halted: Boolean = false,
    val error: String? = null,
    val screenQuarterTurns: Int = 0,
    val layoutMode: Int = NativeCore.LAYOUT_AUTO,
    val dpadOverrideQuarters: Int? = null, // null = Auto
    val autoDpadQuarters: Int = 0,
    val hapticsEnabled: Boolean = true,
) {
    val effectiveDpadQuarters: Int
        get() = dpadOverrideQuarters ?: ((screenQuarterTurns + autoDpadQuarters) and 3)
}

private val ErrorBannerShape = RoundedCornerShape(10.dp)
private val LcdFrameShape = RoundedCornerShape(12.dp)
private val TelemetryShape = RoundedCornerShape(8.dp)

@Composable
fun EmulatorScreen(
    state: EmulatorUiState,
    bitmap: Bitmap?,
    frameTick: Long,
    keymap: KeymapData,
    splitRatio: Float,
    onSplitRatioChange: (Float) -> Unit,
    onSplitRatioCommit: (Float) -> Unit,
    onOpenSettings: () -> Unit,
    onTogglePause: () -> Unit,
    onReset: () -> Unit,
    onCycleRotate: () -> Unit,
    onToggleOrientation: () -> Unit,
    onCycleLayout: () -> Unit,
    onCycleDpadRot: () -> Unit,
    onToggleHaptics: () -> Unit,
    onRawKey: (Int, Boolean) -> Unit,
    onReleaseAll: () -> Unit,
) {
    val cs = MaterialTheme.colorScheme
    val isLandscape = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE

    // Guarantee no stuck keys across orientation changes (button or sensor rotation).
    LaunchedEffect(isLandscape) {
        onReleaseAll()
    }

    Surface(
        modifier = Modifier.fillMaxSize(),
        color = cs.background,
    ) {
        Column(modifier = Modifier.fillMaxSize()) {
            // Compact edge-to-edge top bar (single row in landscape, 2 rows in portrait).
            TopControlBar(
                state = state,
                isLandscape = isLandscape,
                onOpenSettings = onOpenSettings,
                onTogglePause = onTogglePause,
                onReset = onReset,
                onCycleRotate = onCycleRotate,
                onToggleOrientation = onToggleOrientation,
                onCycleLayout = onCycleLayout,
                onCycleDpadRot = onCycleDpadRot,
                onToggleHaptics = onToggleHaptics,
            )

            if (state.error != null) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp, vertical = 4.dp)
                        .background(cs.errorContainer, ErrorBannerShape)
                        .padding(horizontal = 12.dp, vertical = 6.dp),
                ) {
                    Text(
                        text = state.error,
                        color = cs.onErrorContainer,
                        fontSize = 12.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            if (isLandscape) {
                // Shared multi-touch tracker so left D-pad and right numpad work simultaneously.
                val sharedTouch = rememberSharedMultiTouchState(
                    keymap = keymap,
                    dpadQuarterTurns = state.effectiveDpadQuarters,
                    onRawKey = onRawKey,
                    onReleaseAll = onReleaseAll,
                )

                Row(
                    modifier = Modifier
                        .fillMaxSize()
                        .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))
                        .padding(horizontal = 10.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    // Left column: D-pad + OK + LSOFT/RSOFT.
                    LandscapeLeftPad(
                        keymap = keymap,
                        dpadQuarterTurns = state.effectiveDpadQuarters,
                        touchState = sharedTouch,
                        hapticsEnabled = state.hapticsEnabled,
                        onRawKey = onRawKey,
                        modifier = Modifier.weight(1.05f),
                    )

                    // Center column: maximum-height LCD + compact telemetry underneath.
                    Column(
                        modifier = Modifier
                            .weight(1.35f)
                            .fillMaxHeight(),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Box(
                            modifier = Modifier
                                .weight(1f)
                                .fillMaxWidth(),
                            contentAlignment = Alignment.Center,
                        ) {
                            LcdDisplay(bitmap, frameTick, state.screenQuarterTurns, state.fbWidth, state.fbHeight)
                        }
                        TelemetryStrip(state, compact = true)
                    }

                    // Right column: CALL/END + full 3×4 numeric keypad.
                    LandscapeRightPad(
                        keymap = keymap,
                        dpadQuarterTurns = state.effectiveDpadQuarters,
                        touchState = sharedTouch,
                        hapticsEnabled = state.hapticsEnabled,
                        onRawKey = onRawKey,
                        modifier = Modifier.weight(1.05f),
                    )
                }
            } else {
                // Portrait negotiated split between LCD (+ telemetry) and MultiTouchKeypad.
                val density = LocalDensity.current
                val handleHeight = 22.dp
                val telemetryHeight = 30.dp
                val latestRatio by rememberUpdatedState(splitRatio)
                val latestOnChange by rememberUpdatedState(onSplitRatioChange)
                val latestOnCommit by rememberUpdatedState(onSplitRatioCommit)
                var isDraggingDivider by remember { mutableStateOf(false) }

                BoxWithConstraints(
                    modifier = Modifier
                        .fillMaxSize()
                        .navigationBarsPadding()
                        .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))
                        .padding(horizontal = 10.dp, vertical = 2.dp),
                ) {
                    val totalHeight = maxHeight
                    val available = (totalHeight - handleHeight - telemetryHeight - 4.dp).coerceAtLeast(240.dp)
                    val minLcdFrac = (130.dp.value / available.value).coerceIn(0.20f, 0.36f)
                    val maxLcdFrac = (1f - (250.dp.value / available.value)).coerceIn(0.42f, 0.68f)
                    val safeRatio = splitRatio.coerceIn(minLcdFrac, maxLcdFrac.coerceAtLeast(minLcdFrac))

                    val lcdHeight = available * safeRatio
                    val keypadHeight = (available - lcdHeight).coerceAtLeast(220.dp)
                    val availablePx = with(density) { available.toPx() }.coerceAtLeast(1f)

                    Column(
                        modifier = Modifier.fillMaxSize(),
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(lcdHeight),
                            contentAlignment = Alignment.Center,
                        ) {
                            LcdDisplay(bitmap, frameTick, state.screenQuarterTurns, state.fbWidth, state.fbHeight)
                        }

                        TelemetryStrip(
                            state = state,
                            compact = false,
                            modifier = Modifier.height(telemetryHeight),
                        )

                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(handleHeight)
                                .pointerInput(availablePx, minLcdFrac, maxLcdFrac) {
                                    var dragRatio = latestRatio
                                    detectVerticalDragGestures(
                                        onDragStart = {
                                            isDraggingDivider = true
                                            dragRatio = latestRatio
                                        },
                                        onDragEnd = {
                                            isDraggingDivider = false
                                            latestOnCommit(dragRatio)
                                        },
                                        onDragCancel = {
                                            isDraggingDivider = false
                                            latestOnCommit(dragRatio)
                                        },
                                        onVerticalDrag = { change, dragAmount ->
                                            change.consume()
                                            dragRatio = (dragRatio + dragAmount / availablePx)
                                                .coerceIn(minLcdFrac, maxLcdFrac.coerceAtLeast(minLcdFrac))
                                            latestOnChange(dragRatio)
                                        },
                                    )
                                },
                            contentAlignment = Alignment.Center,
                        ) {
                            Box(
                                modifier = Modifier
                                    .width(if (isDraggingDivider) 64.dp else 44.dp)
                                    .height(if (isDraggingDivider) 5.dp else 4.dp)
                                    .background(
                                        if (isDraggingDivider) cs.primary
                                        else cs.outlineVariant.copy(alpha = 0.95f),
                                        CircleShape,
                                    ),
                            )
                        }

                        MultiTouchKeypad(
                            keymap = keymap,
                            dpadQuarterTurns = state.effectiveDpadQuarters,
                            hapticsEnabled = state.hapticsEnabled,
                            onRawKey = onRawKey,
                            onReleaseAll = onReleaseAll,
                            allocatedHeight = keypadHeight,
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(keypadHeight),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun TopControlBar(
    state: EmulatorUiState,
    isLandscape: Boolean,
    onOpenSettings: () -> Unit,
    onTogglePause: () -> Unit,
    onReset: () -> Unit,
    onCycleRotate: () -> Unit,
    onToggleOrientation: () -> Unit,
    onCycleLayout: () -> Unit,
    onCycleDpadRot: () -> Unit,
    onToggleHaptics: () -> Unit,
) {
    val cs = MaterialTheme.colorScheme
    val chipLabel = if (state.chip == NativeCore.CHIP_SC6531BA) "6531BA" else "6531E"
    val layoutLabel = when (state.layoutMode) {
        NativeCore.LAYOUT_128X160 -> "128×160"
        NativeCore.LAYOUT_160X128 -> "160×128"
        else -> "Auto ${state.fbWidth}×${state.fbHeight}"
    }
    val dpadLabel = when (state.dpadOverrideQuarters) {
        null -> "D-Pad: Auto"
        0 -> "D-Pad: 0°"
        1 -> "D-Pad: 90°"
        2 -> "D-Pad: 180°"
        else -> "D-Pad: 270°"
    }
    val statusDotColor = when {
        state.error != null -> cs.error
        state.paused || !state.booted -> Color(0xFFEAB308)
        else -> Color(0xFF22C55E)
    }
    val chipColors = FilterChipDefaults.filterChipColors(
        containerColor = cs.surfaceVariant,
        selectedContainerColor = cs.primaryContainer,
        labelColor = cs.onSurfaceVariant,
        selectedLabelColor = cs.onPrimaryContainer,
    )

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(cs.surface)
            .let { mod ->
                if (isLandscape) {
                    // System bars are hidden in sticky immersive landscape; only protect horizontal cutouts.
                    mod.windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))
                } else {
                    mod.statusBarsPadding().displayCutoutPadding()
                }
            }
            .border(width = 0.5.dp, color = cs.outlineVariant),
    ) {
        if (isLandscape) {
            // Single compact row in landscape so maximum vertical height goes to the LCD & handheld pads.
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 6.dp, vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                IconButton(onClick = onOpenSettings, modifier = Modifier.size(38.dp)) {
                    Icon(Icons.Default.Menu, contentDescription = "Menu", tint = cs.onSurface, modifier = Modifier.size(20.dp))
                }
                Column(modifier = Modifier.width(116.dp)) {
                    Text(
                        text = state.profileName,
                        color = cs.onSurface,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        Box(Modifier.size(6.dp).background(statusDotColor, CircleShape))
                        Text(
                            text = "$chipLabel · ${if (state.paused) "Paused" else if (state.booted) "Run" else "Idle"}",
                            color = cs.onSurfaceVariant,
                            fontSize = 10.sp,
                            maxLines = 1,
                        )
                    }
                }
                Row(
                    modifier = Modifier
                        .weight(1f)
                        .horizontalScroll(rememberScrollState())
                        .padding(horizontal = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    FilterChip(
                        selected = state.layoutMode != NativeCore.LAYOUT_AUTO,
                        onClick = onCycleLayout,
                        label = { Text(layoutLabel, fontSize = 10.sp) },
                        colors = chipColors,
                        modifier = Modifier.height(30.dp),
                    )
                    FilterChip(
                        selected = state.dpadOverrideQuarters != null,
                        onClick = onCycleDpadRot,
                        label = { Text(dpadLabel, fontSize = 10.sp) },
                        colors = chipColors,
                        modifier = Modifier.height(30.dp),
                    )
                    FilterChip(
                        selected = state.screenQuarterTurns != 0,
                        onClick = onCycleRotate,
                        label = { Text("Rot: ${state.screenQuarterTurns * 90}°", fontSize = 10.sp) },
                        colors = chipColors,
                        modifier = Modifier.height(30.dp),
                    )
                    FilterChip(
                        selected = state.hapticsEnabled,
                        onClick = onToggleHaptics,
                        label = { Text(if (state.hapticsEnabled) "Haptics: ON" else "Haptics: OFF", fontSize = 10.sp) },
                        colors = chipColors,
                        modifier = Modifier.height(30.dp),
                    )
                }
                IconButton(onClick = onTogglePause, modifier = Modifier.size(38.dp)) {
                    Icon(
                        imageVector = if (state.paused) Icons.Default.PlayArrow else Icons.Default.Pause,
                        contentDescription = if (state.paused) "Resume" else "Pause",
                        tint = cs.onSurface,
                        modifier = Modifier.size(20.dp),
                    )
                }
                IconButton(onClick = onReset, modifier = Modifier.size(38.dp)) {
                    Icon(Icons.Default.Refresh, contentDescription = "Reset", tint = cs.onSurface, modifier = Modifier.size(20.dp))
                }
                // Top-right Portrait / Landscape toggle button.
                IconButton(onClick = onToggleOrientation, modifier = Modifier.size(38.dp)) {
                    Icon(
                        imageVector = Icons.Default.StayCurrentPortrait,
                        contentDescription = "Switch to Portrait",
                        tint = cs.primary,
                        modifier = Modifier.size(20.dp),
                    )
                }
            }
        } else {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 6.dp, vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onOpenSettings) {
                    Icon(Icons.Default.Menu, contentDescription = "Menu", tint = cs.onSurface)
                }
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = state.profileName,
                        color = cs.onSurface,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Box(Modifier.size(7.dp).background(statusDotColor, CircleShape))
                        Text(
                            text = "$chipLabel · ${if (state.paused) "Paused" else if (state.booted) "Running" else "Idle"}",
                            color = cs.onSurfaceVariant,
                            fontSize = 11.sp,
                        )
                    }
                }
                IconButton(onClick = onTogglePause) {
                    Icon(
                        imageVector = if (state.paused) Icons.Default.PlayArrow else Icons.Default.Pause,
                        contentDescription = if (state.paused) "Resume" else "Pause",
                        tint = cs.onSurface,
                    )
                }
                IconButton(onClick = onReset) {
                    Icon(Icons.Default.Refresh, contentDescription = "Reset", tint = cs.onSurface)
                }
                IconButton(onClick = onCycleRotate) {
                    Icon(
                        Icons.AutoMirrored.Filled.RotateRight,
                        contentDescription = "Rotate LCD",
                        tint = cs.onSurface,
                    )
                }
                // Top-right Portrait / Landscape toggle button.
                IconButton(onClick = onToggleOrientation) {
                    Icon(
                        imageVector = Icons.Default.StayCurrentLandscape,
                        contentDescription = "Switch to Landscape",
                        tint = cs.primary,
                    )
                }
            }

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 12.dp, vertical = 2.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                FilterChip(
                    selected = state.layoutMode != NativeCore.LAYOUT_AUTO,
                    onClick = onCycleLayout,
                    label = { Text(layoutLabel, fontSize = 11.sp) },
                    colors = chipColors,
                )
                FilterChip(
                    selected = state.dpadOverrideQuarters != null,
                    onClick = onCycleDpadRot,
                    label = { Text(dpadLabel, fontSize = 11.sp) },
                    colors = chipColors,
                )
                FilterChip(
                    selected = state.screenQuarterTurns != 0,
                    onClick = onCycleRotate,
                    label = { Text("Rot: ${state.screenQuarterTurns * 90}°", fontSize = 11.sp) },
                    colors = chipColors,
                )
                FilterChip(
                    selected = state.hapticsEnabled,
                    onClick = onToggleHaptics,
                    label = { Text(if (state.hapticsEnabled) "Haptics: ON" else "Haptics: OFF", fontSize = 11.sp) },
                    colors = chipColors,
                )
            }
        }
    }
}

@Composable
private fun LcdDisplay(
    bitmap: Bitmap?,
    @Suppress("UNUSED_PARAMETER") frameTick: Long,
    quarterTurns: Int,
    fbWidth: Int,
    fbHeight: Int,
) {
    val cs = MaterialTheme.colorScheme
    val rotated = (quarterTurns and 1) != 0
    val aspect = (if (rotated) {
        fbHeight.toFloat() / fbWidth.coerceAtLeast(1).toFloat()
    } else {
        fbWidth.toFloat() / fbHeight.coerceAtLeast(1).toFloat()
    }).coerceIn(0.4f, 2.5f)

    // Compute exact largest aspect-preserved box so zero dead vertical/horizontal gap remains.
    BoxWithConstraints(
        modifier = Modifier.fillMaxSize(),
        contentAlignment = Alignment.Center,
    ) {
        val fitWidth = if (maxHeight > 0.dp && maxWidth / maxHeight > aspect) {
            maxHeight * aspect
        } else {
            maxWidth
        }
        val fitHeight = fitWidth / aspect

        Box(
            modifier = Modifier
                .width(fitWidth)
                .height(fitHeight)
                .background(Color.Black, LcdFrameShape)
                .border(2.dp, cs.outlineVariant, LcdFrameShape)
                .padding(2.dp),
            contentAlignment = Alignment.Center,
        ) {
            if (bitmap != null) {
                val imageBitmap = bitmap.asImageBitmap()
                Canvas(modifier = Modifier.fillMaxSize()) {
                    rotate(degrees = (quarterTurns and 3) * 90f) {
                        val dstSize = if (rotated) {
                            IntSize(size.height.toInt(), size.width.toInt())
                        } else {
                            IntSize(size.width.toInt(), size.height.toInt())
                        }
                        val offset = IntOffset(
                            ((size.width - dstSize.width) / 2f).toInt(),
                            ((size.height - dstSize.height) / 2f).toInt(),
                        )
                        drawImage(
                            image = imageBitmap,
                            dstOffset = offset,
                            dstSize = dstSize,
                            filterQuality = FilterQuality.None, // Crisp nearest-neighbor scaling
                        )
                    }
                }
            } else {
                Text(
                    text = "Tap menu to select flash.bin",
                    color = cs.onSurfaceVariant,
                    fontSize = 12.sp,
                )
            }
        }
    }
}

@Composable
private fun TelemetryStrip(
    state: EmulatorUiState,
    compact: Boolean,
    modifier: Modifier = Modifier,
) {
    val cs = MaterialTheme.colorScheme
    val fontSize = if (compact) 9.5.sp else 11.sp
    Row(
        modifier = modifier
            .fillMaxWidth()
            .background(cs.surfaceContainerLow, TelemetryShape)
            .padding(horizontal = if (compact) 8.dp else 12.dp, vertical = if (compact) 3.dp else 4.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = "${"%.1f".format(state.mips)} MIPS · ${"%.0f".format(state.fps)} FPS",
            color = cs.onSurfaceVariant,
            fontFamily = FontFamily.Monospace,
            fontSize = fontSize,
            maxLines = 1,
        )
        Spacer(Modifier.width(6.dp))
        Text(
            text = "PC ${state.pc.toString(16).uppercase().padStart(8, '0')} · K ${state.activeKeyByte.toString(16).uppercase().padStart(2, '0')}",
            color = cs.onSurfaceVariant.copy(alpha = 0.85f),
            fontFamily = FontFamily.Monospace,
            fontSize = fontSize,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
