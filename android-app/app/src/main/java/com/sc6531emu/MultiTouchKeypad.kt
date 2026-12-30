package com.sc6531emu

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver

private object ScCodes {
    const val CALL = 0x01
    const val UP = 0x04
    const val DOWN = 0x05
    const val LEFT = 0x06
    const val RIGHT = 0x07
    const val LSOFT = 0x08
    const val RSOFT = 0x09
    const val OK = 0x0D
    const val HASH = 0x23
    const val STAR = 0x2A
    const val DIGIT_0 = 0x30
    const val DIGIT_1 = 0x31
    const val DIGIT_2 = 0x32
    const val DIGIT_3 = 0x33
    const val DIGIT_4 = 0x34
    const val DIGIT_5 = 0x35
    const val DIGIT_6 = 0x36
    const val DIGIT_7 = 0x37
    const val DIGIT_8 = 0x38
    const val DIGIT_9 = 0x39
}

private data class KeypadButtonSpec(
    val id: String,
    val label: String,
    val subLabel: String? = null,
    val hwCode: Int,
    val accent: Color = Color(0xFF232833),
    val textColor: Color = Color(0xFFE6E9EF),
)

private fun rotateDpadSc(quarterTurns: Int, sc: Int): Int {
    val q = quarterTurns and 3
    if (q == 0) return sc
    val ring = intArrayOf(ScCodes.UP, ScCodes.RIGHT, ScCodes.DOWN, ScCodes.LEFT)
    val idx = ring.indexOf(sc)
    if (idx < 0) return sc
    return ring[(idx + 4 - q) % 4]
}

/**
 * Chunky, true multi-touch keypad driven by a SINGLE [pointerInput] modifier over the
 * entire keypad container (no per-button `clickable`). Supports:
 * - Simultaneous multi-finger holds (e.g., D-pad + Fire/OK/Softkey)
 * - Sliding a thumb across keys (releases old `hwCode`, presses new `hwCode`)
 * - Full latch release on `ACTION_CANCEL`, `ON_PAUSE`/`ON_STOP`, or disposal
 */
@Composable
fun MultiTouchKeypad(
    keymap: KeymapData,
    dpadQuarterTurns: Int,
    hapticsEnabled: Boolean,
    compactLandscape: Boolean,
    onRawKey: (hwCode: Int, pressed: Boolean) -> Unit,
    onReleaseAll: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val haptics = LocalHapticFeedback.current
    val lifecycleOwner = LocalLifecycleOwner.current

    val onRawKeyLatest by rememberUpdatedState(onRawKey)
    val onReleaseAllLatest by rememberUpdatedState(onReleaseAll)
    val hapticsLatest by rememberUpdatedState(hapticsEnabled)

    // Root-relative hitboxes updated whenever layout changes.
    val hitboxes = remember { mutableStateMapOf<Int, Rect>() }
    var containerOrigin by remember { mutableStateOf(Offset.Zero) }
    val activePointers = remember { mutableStateMapOf<PointerId, Int>() }
    val heldCodes = remember { mutableStateMapOf<Int, Boolean>() }

    fun releaseAllLocalAndNative() {
        val prev = activePointers.values.toSet() + heldCodes.keys
        activePointers.clear()
        heldCodes.clear()
        prev.forEach { onRawKeyLatest(it, false) }
        onReleaseAllLatest()
    }

    // Clear latched keys on lifecycle pause/stop or composable disposal.
    DisposableEffect(lifecycleOwner, keymap) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_PAUSE || event == Lifecycle.Event.ON_STOP) {
                releaseAllLocalAndNative()
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
            releaseAllLocalAndNative()
        }
    }

    fun hwFor(sc: Int): Int? = keymap.hwCodeForSc(sc)
    fun hwDpad(sc: Int): Int? = keymap.hwCodeForSc(rotateDpadSc(dpadQuarterTurns, sc))

    val gap = if (compactLandscape) 7.dp else 10.dp
    val softH = if (compactLandscape) 48.dp else 54.dp
    val dpadH = if (compactLandscape) 50.dp else 58.dp
    val numH = if (compactLandscape) 48.dp else 54.dp

    val lsoft = hwFor(ScCodes.LSOFT)?.let { KeypadButtonSpec("ls", "MENU", "LSOFT", it, Color(0xFF263042)) }
    val rsoft = hwFor(ScCodes.RSOFT)?.let { KeypadButtonSpec("rs", "BACK", "RSOFT", it, Color(0xFF263042)) }
    val call = hwFor(ScCodes.CALL)?.let { KeypadButtonSpec("call", "CALL", null, it, Color(0xFF1D4331), Color(0xFF8EF0B5)) }
    val power = KeypadButtonSpec("end", "END", "PWR", NativeCore.KEY_POWER, Color(0xFF472326), Color(0xFFF6B6B1))

    val up = hwDpad(ScCodes.UP)?.let { KeypadButtonSpec("up", "▲", null, it, Color(0xFF29303D)) }
    val down = hwDpad(ScCodes.DOWN)?.let { KeypadButtonSpec("down", "▼", null, it, Color(0xFF29303D)) }
    val left = hwDpad(ScCodes.LEFT)?.let { KeypadButtonSpec("left", "◀", null, it, Color(0xFF29303D)) }
    val right = hwDpad(ScCodes.RIGHT)?.let { KeypadButtonSpec("right", "▶", null, it, Color(0xFF29303D)) }
    val ok = hwFor(ScCodes.OK)?.let { KeypadButtonSpec("ok", "OK", null, it, Color(0xFF254B88), Color.White) }

    val digitRows = listOf(
        listOf(
            Triple("1", null, ScCodes.DIGIT_1),
            Triple("2", "ABC", ScCodes.DIGIT_2),
            Triple("3", "DEF", ScCodes.DIGIT_3),
        ),
        listOf(
            Triple("4", "GHI", ScCodes.DIGIT_4),
            Triple("5", "JKL", ScCodes.DIGIT_5),
            Triple("6", "MNO", ScCodes.DIGIT_6),
        ),
        listOf(
            Triple("7", "PQRS", ScCodes.DIGIT_7),
            Triple("8", "TUV", ScCodes.DIGIT_8),
            Triple("9", "WXYZ", ScCodes.DIGIT_9),
        ),
        listOf(
            Triple("*", null, ScCodes.STAR),
            Triple("0", "+", ScCodes.DIGIT_0),
            Triple("#", null, ScCodes.HASH),
        ),
    )

    Column(
        modifier = modifier
            .clip(RoundedCornerShape(18.dp))
            .background(Color(0xFF15181F))
            .border(1.dp, Color(0xFF262C36), RoundedCornerShape(18.dp))
            .padding(if (compactLandscape) 10.dp else 14.dp)
            .onGloballyPositioned { coords ->
                containerOrigin = coords.boundsInRoot().topLeft
            }
            // Single multi-touch gesture handler covering EVERY key in this container.
            .pointerInput(keymap, dpadQuarterTurns) {
                fun hitTest(localPos: Offset): Int? {
                    val rootPos = containerOrigin + localPos
                    for ((hwCode, rect) in hitboxes) {
                        if (rect.contains(rootPos)) return hwCode
                    }
                    return null
                }

                fun syncHeldMap() {
                    val activeSet = activePointers.values.toSet()
                    val toRelease = heldCodes.keys.filter { it !in activeSet }
                    for (code in toRelease) {
                        heldCodes.remove(code)
                        onRawKeyLatest(code, false)
                    }
                    for (code in activeSet) {
                        if (heldCodes[code] != true) {
                            heldCodes[code] = true
                            onRawKeyLatest(code, true)
                            if (hapticsLatest) {
                                haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                            }
                        }
                    }
                }

                awaitEachGesture {
                    try {
                        while (true) {
                            val event = awaitPointerEvent()
                            var anyPressed = false
                            for (change in event.changes) {
                                if (change.pressed) {
                                    anyPressed = true
                                    val hit = hitTest(change.position)
                                    if (hit != null) {
                                        activePointers[change.id] = hit
                                    } else {
                                        activePointers.remove(change.id)
                                    }
                                } else {
                                    activePointers.remove(change.id)
                                }
                                change.consume()
                            }
                            syncHeldMap()
                            if (!anyPressed) break
                        }
                    } finally {
                        // Guarantees no stuck keys on ACTION_CANCEL or gesture interruption.
                        if (activePointers.isNotEmpty() || heldCodes.isNotEmpty()) {
                            activePointers.clear()
                            val toRelease = heldCodes.keys.toList()
                            heldCodes.clear()
                            toRelease.forEach { onRawKeyLatest(it, false) }
                        }
                    }
                }
            },
        verticalArrangement = Arrangement.spacedBy(gap),
    ) {
        // Softkeys + Call/End clustered cleanly around the chunky D-pad.
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(gap),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(gap),
            ) {
                lsoft?.let { KeypadCap(it, heldCodes[it.hwCode] == true, softH, hitboxes) }
                call?.let { KeypadCap(it, heldCodes[it.hwCode] == true, softH, hitboxes) }
            }

            // Center 3×3 cross D-pad + OK.
            Column(
                modifier = Modifier.weight(1.7f),
                verticalArrangement = Arrangement.spacedBy(gap - 2.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(gap - 2.dp),
                ) {
                    Spacer(Modifier.weight(1f))
                    Box(Modifier.weight(1.25f)) {
                        up?.let { KeypadCap(it, heldCodes[it.hwCode] == true, dpadH, hitboxes) }
                    }
                    Spacer(Modifier.weight(1f))
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(gap - 2.dp),
                ) {
                    Box(Modifier.weight(1.1f)) {
                        left?.let { KeypadCap(it, heldCodes[it.hwCode] == true, dpadH, hitboxes) }
                    }
                    Box(Modifier.weight(1.25f)) {
                        ok?.let { KeypadCap(it, heldCodes[it.hwCode] == true, dpadH, hitboxes) }
                    }
                    Box(Modifier.weight(1.1f)) {
                        right?.let { KeypadCap(it, heldCodes[it.hwCode] == true, dpadH, hitboxes) }
                    }
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(gap - 2.dp),
                ) {
                    Spacer(Modifier.weight(1f))
                    Box(Modifier.weight(1.25f)) {
                        down?.let { KeypadCap(it, heldCodes[it.hwCode] == true, dpadH, hitboxes) }
                    }
                    Spacer(Modifier.weight(1f))
                }
            }

            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(gap),
            ) {
                rsoft?.let { KeypadCap(it, heldCodes[it.hwCode] == true, softH, hitboxes) }
                KeypadCap(power, heldCodes[power.hwCode] == true, softH, hitboxes)
            }
        }

        Spacer(Modifier.height(if (compactLandscape) 2.dp else 6.dp))

        // Chunky 3×4 numeric grid.
        for (row in digitRows) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(gap),
            ) {
                for ((digit, letters, sc) in row) {
                    val hw = hwFor(sc)
                    Box(Modifier.weight(1f)) {
                        if (hw != null) {
                            KeypadCap(
                                spec = KeypadButtonSpec(digit, digit, letters, hw),
                                pressed = heldCodes[hw] == true,
                                height = numH,
                                hitboxes = hitboxes,
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun KeypadCap(
    spec: KeypadButtonSpec,
    pressed: Boolean,
    height: androidx.compose.ui.unit.Dp,
    hitboxes: MutableMap<Int, Rect>,
) {
    val bg = if (pressed) Color(0xFF3B82F6) else spec.accent
    val border = if (pressed) Color(0xFF93C5FD) else Color(0xFF353D4B)
    val fg = if (pressed) Color.White else spec.textColor
    val shape = RoundedCornerShape(14.dp)

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(height)
            .defaultMinSize(minWidth = 48.dp, minHeight = 48.dp)
            .clip(shape)
            .background(bg)
            .border(if (pressed) 2.dp else 1.dp, border, shape)
            .onGloballyPositioned { coords ->
                hitboxes[spec.hwCode] = coords.boundsInRoot()
            },
        contentAlignment = Alignment.Center,
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text(
                text = spec.label,
                color = fg,
                fontSize = if (spec.label.length == 1) 19.sp else 12.sp,
                fontWeight = FontWeight.SemiBold,
                letterSpacing = if (spec.label.length == 1) 0.sp else 0.5.sp,
            )
            if (spec.subLabel != null) {
                Text(
                    text = spec.subLabel,
                    color = if (pressed) Color(0xFFDBEAFE) else Color(0xFF8E98A8),
                    fontSize = 9.sp,
                    fontWeight = FontWeight.Medium,
                )
            }
        }
    }
}
