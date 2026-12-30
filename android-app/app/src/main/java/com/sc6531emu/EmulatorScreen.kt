package com.sc6531emu

import android.content.res.Configuration
import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.RotateRight
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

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

@Composable
fun EmulatorScreen(
    state: EmulatorUiState,
    bitmap: Bitmap?,
    frameTick: Long,
    keymap: KeymapData,
    onOpenSettings: () -> Unit,
    onTogglePause: () -> Unit,
    onReset: () -> Unit,
    onCycleRotate: () -> Unit,
    onCycleLayout: () -> Unit,
    onCycleDpadRot: () -> Unit,
    onToggleHaptics: () -> Unit,
    onRawKey: (Int, Boolean) -> Unit,
    onReleaseAll: () -> Unit,
) {
    val isLandscape = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE

    Surface(
        modifier = Modifier.fillMaxSize(),
        color = Color(0xFF101318),
    ) {
        Column(modifier = Modifier.fillMaxSize()) {
            // Compact top bar with controls and profile/chip badge.
            TopControlBar(
                state = state,
                onOpenSettings = onOpenSettings,
                onTogglePause = onTogglePause,
                onReset = onReset,
                onCycleRotate = onCycleRotate,
                onCycleLayout = onCycleLayout,
                onCycleDpadRot = onCycleDpadRot,
                onToggleHaptics = onToggleHaptics,
            )

            // Error banner if boot failed or ROM missing.
            if (state.error != null) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp, vertical = 4.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .background(Color(0xFF3B1E20))
                        .border(1.dp, Color(0xFFDC4C46), RoundedCornerShape(8.dp))
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                ) {
                    Text(
                        text = state.error,
                        color = Color(0xFFF6B6B1),
                        fontSize = 12.sp,
                    )
                }
            }

            if (isLandscape) {
                Row(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(10.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxHeight(),
                        contentAlignment = Alignment.Center,
                    ) {
                        LcdDisplay(bitmap, frameTick, state.screenQuarterTurns, state.fbWidth, state.fbHeight)
                    }
                    MultiTouchKeypad(
                        keymap = keymap,
                        dpadQuarterTurns = state.effectiveDpadQuarters,
                        hapticsEnabled = state.hapticsEnabled,
                        compactLandscape = true,
                        onRawKey = onRawKey,
                        onReleaseAll = onReleaseAll,
                        modifier = Modifier.weight(1.15f),
                    )
                }
            } else {
                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f),
                        contentAlignment = Alignment.Center,
                    ) {
                        LcdDisplay(bitmap, frameTick, state.screenQuarterTurns, state.fbWidth, state.fbHeight)
                    }
                    TelemetryStrip(state)
                    MultiTouchKeypad(
                        keymap = keymap,
                        dpadQuarterTurns = state.effectiveDpadQuarters,
                        hapticsEnabled = state.hapticsEnabled,
                        compactLandscape = false,
                        onRawKey = onRawKey,
                        onReleaseAll = onReleaseAll,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
        }
    }
}

@Composable
private fun TopControlBar(
    state: EmulatorUiState,
    onOpenSettings: () -> Unit,
    onTogglePause: () -> Unit,
    onReset: () -> Unit,
    onCycleRotate: () -> Unit,
    onCycleLayout: () -> Unit,
    onCycleDpadRot: () -> Unit,
    onToggleHaptics: () -> Unit,
) {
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

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(Color(0xFF171A20))
            .border(1.dp, Color(0xFF262C36)),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 6.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onOpenSettings) {
                Icon(Icons.Default.Menu, contentDescription = "Profiles & Settings", tint = Color(0xFFE6E9EF))
            }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = state.profileName,
                    color = Color(0xFFE6E9EF),
                    fontSize = 14.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                )
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Box(
                        modifier = Modifier
                            .size(7.dp)
                            .clip(CircleShape)
                            .background(
                                when {
                                    state.error != null -> Color(0xFFDC4C46)
                                    state.paused || !state.booted -> Color(0xFFEAB308)
                                    else -> Color(0xFF22C55E)
                                }
                            )
                    )
                    Text(
                        text = "$chipLabel · ${if (state.paused) "Paused" else if (state.booted) "Running" else "Idle"}",
                        color = Color(0xFF8E98A8),
                        fontSize = 11.sp,
                    )
                }
            }
            IconButton(onClick = onTogglePause) {
                Icon(
                    imageVector = if (state.paused) Icons.Default.PlayArrow else Icons.Default.Pause,
                    contentDescription = if (state.paused) "Resume" else "Pause",
                    tint = Color(0xFFE6E9EF),
                )
            }
            IconButton(onClick = onReset) {
                Icon(Icons.Default.Refresh, contentDescription = "Reset", tint = Color(0xFFE6E9EF))
            }
            IconButton(onClick = onCycleRotate) {
                Icon(Icons.Default.RotateRight, contentDescription = "Rotate LCD", tint = Color(0xFFE6E9EF))
            }
        }

        // Scrollable compact toggle pills (Layout, D-Pad rotation, Haptics).
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState())
                .padding(horizontal = 12.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val chipColors = FilterChipDefaults.filterChipColors(
                containerColor = Color(0xFF1F242D),
                selectedContainerColor = Color(0xFF254B88),
                labelColor = Color(0xFFC9D0DC),
                selectedLabelColor = Color.White,
            )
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

@Composable
private fun LcdDisplay(
    bitmap: Bitmap?,
    @Suppress("UNUSED_PARAMETER") frameTick: Long,
    quarterTurns: Int,
    fbWidth: Int,
    fbHeight: Int,
) {
    val rotated = (quarterTurns and 1) != 0
    val aspect = if (rotated) {
        fbHeight.toFloat() / fbWidth.coerceAtLeast(1).toFloat()
    } else {
        fbWidth.toFloat() / fbHeight.coerceAtLeast(1).toFloat()
    }

    Box(
        modifier = Modifier
            .aspectRatio(aspect.coerceIn(0.4f, 2.5f))
            .clip(RoundedCornerShape(10.dp))
            .background(Color.Black)
            .border(2.dp, Color(0xFF2A303B), RoundedCornerShape(10.dp))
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
                color = Color(0xFF8E98A8),
                fontSize = 12.sp,
            )
        }
    }
}

@Composable
private fun TelemetryStrip(state: EmulatorUiState) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(8.dp))
            .background(Color(0xFF15181F))
            .padding(horizontal = 12.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = "${"%.1f".format(state.mips)} MIPS  ·  ${"%.0f".format(state.fps)} FPS",
            color = Color(0xFF9AA5B6),
            fontFamily = FontFamily.Monospace,
            fontSize = 11.sp,
        )
        Spacer(Modifier.width(8.dp))
        Text(
            text = "PC 0x${state.pc.toString(16).uppercase().padStart(8, '0')}  ·  KEY 0x${state.activeKeyByte.toString(16).uppercase().padStart(2, '0')}",
            color = Color(0xFF7D8798),
            fontFamily = FontFamily.Monospace,
            fontSize = 11.sp,
        )
    }
}
