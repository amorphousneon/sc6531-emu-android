package com.sc6531emu

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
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
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner

object ScCodes {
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

private enum class KeyCapStyle { NORMAL, SOFT, OK, CALL, END }

private data class KeypadButtonSpec(
    val id: String,
    val label: String,
    val subLabel: String? = null,
    val hwCode: Int,
    val style: KeyCapStyle = KeyCapStyle.NORMAL,
)

private fun rotateDpadSc(quarterTurns: Int, sc: Int): Int {
    val q = quarterTurns and 3
    if (q == 0) return sc
    val ring = intArrayOf(ScCodes.UP, ScCodes.RIGHT, ScCodes.DOWN, ScCodes.LEFT)
    val idx = ring.indexOf(sc)
    if (idx < 0) return sc
    return ring[(idx + 4 - q) % 4]
}

// Subtle unmistakable hardware tints for CALL (green) and END (crimson) regardless of Material You palette.
private val CallTint = Color(0xFF1F4D37)
private val CallText = Color(0xFF98F2BF)
private val CallBorder = Color(0xFF337355)

private val EndTint = Color(0xFF532429)
private val EndText = Color(0xFFF9B8B4)
private val EndBorder = Color(0xFF833B42)

/**
 * Tactile, true multi-touch keypad driven by a SINGLE [pointerInput] modifier over the
 * entire keypad container (no per-button `clickable`). Supports:
 * - Simultaneous multi-finger holds (e.g., D-pad + Fire/OK/Softkey)
 * - Sliding a thumb across keys (releases old `hwCode`, presses new `hwCode`)
 * - Full latch release on `ACTION_CANCEL`, `ON_PAUSE`/`ON_STOP`, or disposal
 * - Dynamic Material You colors + proportional height/font scaling from split ratio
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
    allocatedHeight: Dp? = null,
) {
    val cs = MaterialTheme.colorScheme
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

    // Scale row heights, gaps, and typography proportionally when portrait split allocates height.
    val basePadV = if (compactLandscape) 8.dp else 12.dp
    val basePadH = if (compactLandscape) 9.dp else 12.dp
    val baseGap = if (compactLandscape) 6.dp else 8.dp
    val scale = if (allocatedHeight != null) {
        // Default portrait total height ≈ 435dp.
        ((allocatedHeight.value - 24f) / 412f).coerceIn(0.62f, 1.48f)
    } else {
        1f
    }

    val gap = (baseGap.value * scale.coerceIn(0.75f, 1.25f)).dp
    val innerGap = (gap.value - 1.5f).coerceAtLeast(4f).dp
    val sectionSpacer = (4f * scale.coerceIn(0.5f, 1.4f)).dp

    // Exact height math so 3 D-pad rows + 4 numeric rows fit comfortably inside allocatedHeight.
    val (softH, dpadH, numH) = if (allocatedHeight != null) {
        val usable = (allocatedHeight - basePadV * 2 - gap * 4 - innerGap * 2 - sectionSpacer).coerceAtLeast(220.dp)
        // Proportions: D-pad area (3 rows) = 3 * 0.92 = 2.76, softkeys (2 rows) = 2 * 1.38 = 2.76, numpad (4 rows) = 4 * 1.0 = 4.0
        val unit = usable / 6.76f
        val d = (unit * 0.92f).coerceIn(30.dp, 76.dp)
        val s = ((d * 3f + innerGap * 2f - gap) / 2f).coerceIn(40.dp, 110.dp)
        val n = (unit * 1.0f).coerceIn(32.dp, 78.dp)
        Triple(s, d, n)
    } else {
        if (compactLandscape) Triple(48.dp, 46.dp, 46.dp)
        else Triple(56.dp, 54.dp, 52.dp)
    }

    val primaryFontSp = (if (compactLandscape) 17f else 19f) * scale.coerceIn(0.80f, 1.30f)
    val labelFontSp = (if (compactLandscape) 11f else 12f) * scale.coerceIn(0.82f, 1.22f)
    val subFontSp = (9f * scale.coerceIn(0.80f, 1.20f)).sp
    val cornerRadius = (14f * scale.coerceIn(0.85f, 1.15f)).dp

    val lsoft = hwFor(ScCodes.LSOFT)?.let { KeypadButtonSpec("ls", "MENU", "LSOFT", it, KeyCapStyle.SOFT) }
    val rsoft = hwFor(ScCodes.RSOFT)?.let { KeypadButtonSpec("rs", "BACK", "RSOFT", it, KeyCapStyle.SOFT) }
    val call = hwFor(ScCodes.CALL)?.let { KeypadButtonSpec("call", "CALL", null, it, KeyCapStyle.CALL) }
    val power = KeypadButtonSpec("end", "END", "PWR", NativeCore.KEY_POWER, KeyCapStyle.END)

    val up = hwDpad(ScCodes.UP)?.let { KeypadButtonSpec("up", "▲", null, it, KeyCapStyle.SOFT) }
    val down = hwDpad(ScCodes.DOWN)?.let { KeypadButtonSpec("down", "▼", null, it, KeyCapStyle.SOFT) }
    val left = hwDpad(ScCodes.LEFT)?.let { KeypadButtonSpec("left", "◀", null, it, KeyCapStyle.SOFT) }
    val right = hwDpad(ScCodes.RIGHT)?.let { KeypadButtonSpec("right", "▶", null, it, KeyCapStyle.SOFT) }
    val ok = hwFor(ScCodes.OK)?.let { KeypadButtonSpec("ok", "OK", null, it, KeyCapStyle.OK) }

    val digitRows = listOf(
        listOf(
            Triple("1", " ", ScCodes.DIGIT_1),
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
            Triple("*", " ", ScCodes.STAR),
            Triple("0", "+", ScCodes.DIGIT_0),
            Triple("#", " ", ScCodes.HASH),
        ),
    )

    val deckShape = RoundedCornerShape(20.dp)

    Column(
        modifier = modifier
            .clip(deckShape)
            .background(
                Brush.verticalGradient(
                    listOf(
                        lerp(cs.surfaceContainer, cs.surfaceContainerHigh, 0.35f),
                        cs.surfaceContainerLow,
                    )
                )
            )
            .border(1.dp, cs.outlineVariant.copy(alpha = 0.85f), deckShape)
            .padding(horizontal = basePadH, vertical = basePadV)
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
                lsoft?.let {
                    KeypadCap(
                        it, heldCodes[it.hwCode] == true, softH, cornerRadius,
                        primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes,
                    )
                }
                call?.let {
                    KeypadCap(
                        it, heldCodes[it.hwCode] == true, softH, cornerRadius,
                        primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes,
                    )
                }
            }

            // Center 3×3 cross D-pad + OK.
            Column(
                modifier = Modifier.weight(1.7f),
                verticalArrangement = Arrangement.spacedBy(innerGap),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(innerGap),
                ) {
                    Spacer(Modifier.weight(1f))
                    Box(Modifier.weight(1.25f)) {
                        up?.let {
                            KeypadCap(
                                it, heldCodes[it.hwCode] == true, dpadH, cornerRadius,
                                primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes,
                            )
                        }
                    }
                    Spacer(Modifier.weight(1f))
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(innerGap),
                ) {
                    Box(Modifier.weight(1.1f)) {
                        left?.let {
                            KeypadCap(
                                it, heldCodes[it.hwCode] == true, dpadH, cornerRadius,
                                primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes,
                            )
                        }
                    }
                    Box(Modifier.weight(1.25f)) {
                        ok?.let {
                            KeypadCap(
                                it, heldCodes[it.hwCode] == true, dpadH, cornerRadius + 2.dp,
                                primaryFontSp.sp, (labelFontSp + 1f).sp, subFontSp, hitboxes,
                            )
                        }
                    }
                    Box(Modifier.weight(1.1f)) {
                        right?.let {
                            KeypadCap(
                                it, heldCodes[it.hwCode] == true, dpadH, cornerRadius,
                                primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes,
                            )
                        }
                    }
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(innerGap),
                ) {
                    Spacer(Modifier.weight(1f))
                    Box(Modifier.weight(1.25f)) {
                        down?.let {
                            KeypadCap(
                                it, heldCodes[it.hwCode] == true, dpadH, cornerRadius,
                                primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes,
                            )
                        }
                    }
                    Spacer(Modifier.weight(1f))
                }
            }

            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(gap),
            ) {
                rsoft?.let {
                    KeypadCap(
                        it, heldCodes[it.hwCode] == true, softH, cornerRadius,
                        primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes,
                    )
                }
                KeypadCap(
                    power, heldCodes[power.hwCode] == true, softH, cornerRadius,
                    primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes,
                )
            }
        }

        Spacer(Modifier.height(sectionSpacer))

        // Tactile 3×4 numeric grid.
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
                                spec = KeypadButtonSpec(digit, digit, letters, hw, KeyCapStyle.NORMAL),
                                pressed = heldCodes[hw] == true,
                                height = numH,
                                cornerRadius = cornerRadius,
                                digitFontSize = primaryFontSp.sp,
                                labelFontSize = labelFontSp.sp,
                                subFontSize = subFontSp,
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
    height: Dp,
    cornerRadius: Dp,
    digitFontSize: TextUnit,
    labelFontSize: TextUnit,
    subFontSize: TextUnit,
    hitboxes: MutableMap<Int, Rect>,
) {
    val cs = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(cornerRadius)

    val pressScale by animateFloatAsState(
        targetValue = if (pressed) 0.955f else 1f,
        animationSpec = spring(stiffness = 1400f, dampingRatio = 0.72f),
        label = "key_scale",
    )

    val baseTop: Color
    val baseBottom: Color
    val baseBorder: Color
    val baseFg: Color
    val baseSub: Color

    when (spec.style) {
        KeyCapStyle.OK -> {
            baseTop = lerp(cs.primaryContainer, cs.primary, 0.35f)
            baseBottom = lerp(cs.primaryContainer, Color.Black, 0.16f)
            baseBorder = cs.primary.copy(alpha = 0.65f)
            baseFg = cs.onPrimaryContainer
            baseSub = cs.onPrimaryContainer.copy(alpha = 0.8f)
        }
        KeyCapStyle.CALL -> {
            baseTop = lerp(CallTint, Color.White, 0.08f)
            baseBottom = lerp(CallTint, Color.Black, 0.22f)
            baseBorder = CallBorder
            baseFg = CallText
            baseSub = CallText.copy(alpha = 0.75f)
        }
        KeyCapStyle.END -> {
            baseTop = lerp(EndTint, Color.White, 0.08f)
            baseBottom = lerp(EndTint, Color.Black, 0.22f)
            baseBorder = EndBorder
            baseFg = EndText
            baseSub = EndText.copy(alpha = 0.75f)
        }
        KeyCapStyle.SOFT -> {
            baseTop = lerp(cs.surfaceContainerHighest, cs.surfaceVariant, 0.35f)
            baseBottom = lerp(cs.surfaceContainerHigh, Color.Black, 0.18f)
            baseBorder = cs.outline.copy(alpha = 0.45f)
            baseFg = cs.onSurface
            baseSub = cs.onSurfaceVariant.copy(alpha = 0.85f)
        }
        KeyCapStyle.NORMAL -> {
            baseTop = lerp(cs.surfaceContainerHigh, cs.surfaceVariant, 0.4f)
            baseBottom = lerp(cs.surfaceContainer, Color.Black, 0.14f)
            baseBorder = cs.outlineVariant.copy(alpha = 0.9f)
            baseFg = cs.onSurface
            baseSub = cs.onSurfaceVariant.copy(alpha = 0.78f)
        }
    }

    val topColor = if (pressed) lerp(cs.primary, cs.primaryContainer, 0.22f) else baseTop
    val bottomColor = if (pressed) cs.primaryContainer else baseBottom
    val borderColor = if (pressed) cs.primary else baseBorder
    val fgColor = if (pressed) cs.onPrimary else baseFg
    val subColor = if (pressed) cs.onPrimary.copy(alpha = 0.82f) else baseSub

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(height)
            .defaultMinSize(minWidth = 42.dp, minHeight = 30.dp)
            .graphicsLayer {
                scaleX = pressScale
                scaleY = pressScale
            }
            .clip(shape)
            .background(Brush.verticalGradient(listOf(topColor, bottomColor)))
            // Crisp top-edge specular highlight for tactile hardware keycap feel.
            .drawWithContent {
                drawContent()
                val highlightAlpha = if (pressed) 0.28f else 0.10f
                drawLine(
                    color = Color.White.copy(alpha = highlightAlpha),
                    start = Offset(cornerRadius.toPx() * 0.5f, 1.5f),
                    end = Offset(size.width - cornerRadius.toPx() * 0.5f, 1.5f),
                    strokeWidth = 2f,
                )
            }
            .border(if (pressed) 1.5.dp else 1.dp, borderColor, shape)
            .onGloballyPositioned { coords ->
                hitboxes[spec.hwCode] = coords.boundsInRoot()
            },
        contentAlignment = Alignment.Center,
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Text(
                text = spec.label,
                color = fgColor,
                fontSize = if (spec.label.length == 1) digitFontSize else labelFontSize,
                fontWeight = if (spec.style == KeyCapStyle.OK) FontWeight.Bold else FontWeight.SemiBold,
                letterSpacing = if (spec.label.length == 1) 0.sp else 0.6.sp,
                lineHeight = if (spec.label.length == 1) digitFontSize else labelFontSize,
            )
            if (spec.subLabel != null) {
                Text(
                    text = spec.subLabel,
                    color = subColor,
                    fontSize = subFontSize,
                    fontWeight = FontWeight.Medium,
                    letterSpacing = 0.5.sp,
                    lineHeight = subFontSize,
                )
            }
        }
    }
}
