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
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.hapticfeedback.HapticFeedback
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

private val DigitRows = listOf(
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

/**
 * Shared multi-touch state tracker spanning one or more keypad zones (e.g. left D-pad column
 * and right numpad column in landscape). Each zone owns its own active-pointer map so an
 * `ACTION_CANCEL` on one thumb never clobbers a simultaneous hold on the opposite side.
 */
@Stable
class SharedMultiTouchState {
    private val zonePointers = mutableMapOf<String, MutableMap<PointerId, Int>>()
    val heldCodes = mutableStateMapOf<Int, Boolean>()

    fun updatePointer(
        zone: String,
        pointerId: PointerId,
        hwCode: Int?,
        onRawKey: (Int, Boolean) -> Unit,
        hapticsEnabled: Boolean,
        haptics: HapticFeedback,
    ) {
        val map = zonePointers.getOrPut(zone) { mutableMapOf() }
        if (hwCode != null) map[pointerId] = hwCode else map.remove(pointerId)
        sync(onRawKey, hapticsEnabled, haptics)
    }

    fun removePointer(
        zone: String,
        pointerId: PointerId,
        onRawKey: (Int, Boolean) -> Unit,
        hapticsEnabled: Boolean,
        haptics: HapticFeedback,
    ) {
        zonePointers[zone]?.remove(pointerId)
        sync(onRawKey, hapticsEnabled, haptics)
    }

    fun clearZone(
        zone: String,
        onRawKey: (Int, Boolean) -> Unit,
        hapticsEnabled: Boolean,
        haptics: HapticFeedback,
    ) {
        zonePointers[zone]?.clear()
        sync(onRawKey, hapticsEnabled, haptics)
    }

    fun releaseAll(onRawKey: (Int, Boolean) -> Unit, onReleaseAll: () -> Unit) {
        val prev = heldCodes.keys.toList()
        zonePointers.values.forEach { it.clear() }
        heldCodes.clear()
        prev.forEach { onRawKey(it, false) }
        onReleaseAll()
    }

    private fun sync(
        onRawKey: (Int, Boolean) -> Unit,
        hapticsEnabled: Boolean,
        haptics: HapticFeedback,
    ) {
        val activeSet = buildSet {
            for (m in zonePointers.values) addAll(m.values)
        }
        val toRelease = heldCodes.keys.filter { it !in activeSet }
        for (code in toRelease) {
            heldCodes.remove(code)
            onRawKey(code, false)
        }
        for (code in activeSet) {
            if (heldCodes[code] != true) {
                heldCodes[code] = true
                onRawKey(code, true)
                if (hapticsEnabled) {
                    haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                }
            }
        }
    }
}

@Composable
fun rememberSharedMultiTouchState(
    keymap: KeymapData,
    dpadQuarterTurns: Int,
    onRawKey: (hwCode: Int, pressed: Boolean) -> Unit,
    onReleaseAll: () -> Unit,
): SharedMultiTouchState {
    val state = remember(keymap, dpadQuarterTurns) { SharedMultiTouchState() }
    val lifecycleOwner = LocalLifecycleOwner.current
    val onRawKeyLatest by rememberUpdatedState(onRawKey)
    val onReleaseAllLatest by rememberUpdatedState(onReleaseAll)

    DisposableEffect(lifecycleOwner, state) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_PAUSE || event == Lifecycle.Event.ON_STOP) {
                state.releaseAll(onRawKeyLatest, onReleaseAllLatest)
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
            state.releaseAll(onRawKeyLatest, onReleaseAllLatest)
        }
    }
    return state
}

private fun Modifier.multiTouchZone(
    zoneId: String,
    state: SharedMultiTouchState,
    hitboxes: Map<Int, Rect>,
    containerOriginProvider: () -> Offset,
    keymap: KeymapData,
    dpadQuarterTurns: Int,
    hapticsEnabledProvider: () -> Boolean,
    haptics: HapticFeedback,
    onRawKeyProvider: () -> (Int, Boolean) -> Unit,
): Modifier = this.pointerInput(zoneId, state, keymap, dpadQuarterTurns) {
    fun hitTest(localPos: Offset): Int? {
        val rootPos = containerOriginProvider() + localPos
        for ((hwCode, rect) in hitboxes) {
            if (rect.contains(rootPos)) return hwCode
        }
        return null
    }

    awaitEachGesture {
        try {
            while (true) {
                val event = awaitPointerEvent()
                var anyPressed = false
                for (change in event.changes) {
                    if (change.pressed) {
                        anyPressed = true
                        state.updatePointer(
                            zone = zoneId,
                            pointerId = change.id,
                            hwCode = hitTest(change.position),
                            onRawKey = onRawKeyProvider(),
                            hapticsEnabled = hapticsEnabledProvider(),
                            haptics = haptics,
                        )
                    } else {
                        state.removePointer(
                            zone = zoneId,
                            pointerId = change.id,
                            onRawKey = onRawKeyProvider(),
                            hapticsEnabled = hapticsEnabledProvider(),
                            haptics = haptics,
                        )
                    }
                    change.consume()
                }
                if (!anyPressed) break
            }
        } finally {
            state.clearZone(
                zone = zoneId,
                onRawKey = onRawKeyProvider(),
                hapticsEnabled = hapticsEnabledProvider(),
                haptics = haptics,
            )
        }
    }
}

/* -------------------------------------------------------------------------- */
/* Portrait full-deck keypad                                                  */
/* -------------------------------------------------------------------------- */

@Composable
fun MultiTouchKeypad(
    keymap: KeymapData,
    dpadQuarterTurns: Int,
    hapticsEnabled: Boolean,
    onRawKey: (hwCode: Int, pressed: Boolean) -> Unit,
    onReleaseAll: () -> Unit,
    modifier: Modifier = Modifier,
    allocatedHeight: Dp? = null,
) {
    val cs = MaterialTheme.colorScheme
    val haptics = LocalHapticFeedback.current
    val onRawKeyLatest by rememberUpdatedState(onRawKey)
    val hapticsLatest by rememberUpdatedState(hapticsEnabled)
    val touchState = rememberSharedMultiTouchState(keymap, dpadQuarterTurns, onRawKey, onReleaseAll)

    val hitboxes = remember(keymap, dpadQuarterTurns) { mutableStateMapOf<Int, Rect>() }
    var containerOrigin by remember { mutableStateOf(Offset.Zero) }

    fun hwFor(sc: Int): Int? = keymap.hwCodeForSc(sc)
    fun hwDpad(sc: Int): Int? = keymap.hwCodeForSc(rotateDpadSc(dpadQuarterTurns, sc))

    val basePadV = 12.dp
    val basePadH = 12.dp
    val baseGap = 8.dp
    val scale = if (allocatedHeight != null) {
        ((allocatedHeight.value - 24f) / 412f).coerceIn(0.62f, 1.48f)
    } else {
        1f
    }

    val gap = (baseGap.value * scale.coerceIn(0.75f, 1.25f)).dp
    val innerGap = (gap.value - 1.5f).coerceAtLeast(4f).dp
    val sectionSpacer = (4f * scale.coerceIn(0.5f, 1.4f)).dp

    val (softH, dpadH, numH) = if (allocatedHeight != null) {
        val usable = (allocatedHeight - basePadV * 2 - gap * 4 - innerGap * 2 - sectionSpacer).coerceAtLeast(220.dp)
        val unit = usable / 6.76f
        val d = (unit * 0.92f).coerceIn(30.dp, 76.dp)
        val s = ((d * 3f + innerGap * 2f - gap) / 2f).coerceIn(40.dp, 110.dp)
        val n = (unit * 1.0f).coerceIn(32.dp, 78.dp)
        Triple(s, d, n)
    } else {
        Triple(56.dp, 54.dp, 52.dp)
    }

    val primaryFontSp = 19f * scale.coerceIn(0.80f, 1.30f)
    val labelFontSp = 12f * scale.coerceIn(0.82f, 1.22f)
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

    val deckShape = RoundedCornerShape(20.dp)

    Column(
        modifier = modifier
            .background(
                Brush.verticalGradient(
                    listOf(
                        lerp(cs.surfaceContainer, cs.surfaceContainerHigh, 0.35f),
                        cs.surfaceContainerLow,
                    )
                ),
                deckShape,
            )
            .border(1.dp, cs.outlineVariant.copy(alpha = 0.85f), deckShape)
            .padding(horizontal = basePadH, vertical = basePadV)
            .onGloballyPositioned { coords -> containerOrigin = coords.boundsInRoot().topLeft }
            .multiTouchZone(
                zoneId = "portrait",
                state = touchState,
                hitboxes = hitboxes,
                containerOriginProvider = { containerOrigin },
                keymap = keymap,
                dpadQuarterTurns = dpadQuarterTurns,
                hapticsEnabledProvider = { hapticsLatest },
                haptics = haptics,
                onRawKeyProvider = { onRawKeyLatest },
            ),
        verticalArrangement = Arrangement.spacedBy(gap),
    ) {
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
                    KeypadCap(it, touchState.heldCodes[it.hwCode] == true, cornerRadius, primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes, Modifier.fillMaxWidth().height(softH))
                }
                call?.let {
                    KeypadCap(it, touchState.heldCodes[it.hwCode] == true, cornerRadius, primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes, Modifier.fillMaxWidth().height(softH))
                }
            }

            Column(
                modifier = Modifier.weight(1.7f),
                verticalArrangement = Arrangement.spacedBy(innerGap),
            ) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(innerGap)) {
                    Spacer(Modifier.weight(1f))
                    Box(Modifier.weight(1.25f)) {
                        up?.let {
                            KeypadCap(it, touchState.heldCodes[it.hwCode] == true, cornerRadius, primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes, Modifier.fillMaxWidth().height(dpadH))
                        }
                    }
                    Spacer(Modifier.weight(1f))
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(innerGap)) {
                    Box(Modifier.weight(1.1f)) {
                        left?.let {
                            KeypadCap(it, touchState.heldCodes[it.hwCode] == true, cornerRadius, primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes, Modifier.fillMaxWidth().height(dpadH))
                        }
                    }
                    Box(Modifier.weight(1.25f)) {
                        ok?.let {
                            KeypadCap(it, touchState.heldCodes[it.hwCode] == true, cornerRadius + 2.dp, primaryFontSp.sp, (labelFontSp + 1f).sp, subFontSp, hitboxes, Modifier.fillMaxWidth().height(dpadH))
                        }
                    }
                    Box(Modifier.weight(1.1f)) {
                        right?.let {
                            KeypadCap(it, touchState.heldCodes[it.hwCode] == true, cornerRadius, primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes, Modifier.fillMaxWidth().height(dpadH))
                        }
                    }
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(innerGap)) {
                    Spacer(Modifier.weight(1f))
                    Box(Modifier.weight(1.25f)) {
                        down?.let {
                            KeypadCap(it, touchState.heldCodes[it.hwCode] == true, cornerRadius, primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes, Modifier.fillMaxWidth().height(dpadH))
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
                    KeypadCap(it, touchState.heldCodes[it.hwCode] == true, cornerRadius, primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes, Modifier.fillMaxWidth().height(softH))
                }
                KeypadCap(power, touchState.heldCodes[power.hwCode] == true, cornerRadius, primaryFontSp.sp, labelFontSp.sp, subFontSp, hitboxes, Modifier.fillMaxWidth().height(softH))
            }
        }

        Spacer(Modifier.height(sectionSpacer))

        for (row in DigitRows) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
                for ((digit, letters, sc) in row) {
                    val hw = hwFor(sc)
                    Box(Modifier.weight(1f)) {
                        if (hw != null) {
                            KeypadCap(
                                spec = KeypadButtonSpec(digit, digit, letters, hw, KeyCapStyle.NORMAL),
                                pressed = touchState.heldCodes[hw] == true,
                                cornerRadius = cornerRadius,
                                digitFontSize = primaryFontSp.sp,
                                labelFontSize = labelFontSp.sp,
                                subFontSize = subFontSp,
                                hitboxes = hitboxes,
                                modifier = Modifier.fillMaxWidth().height(numH),
                            )
                        }
                    }
                }
            }
        }
    }
}

/* -------------------------------------------------------------------------- */
/* Landscape handheld LEFT column (D-pad + OK + LSOFT / RSOFT)                */
/* -------------------------------------------------------------------------- */

@Composable
fun LandscapeLeftPad(
    keymap: KeymapData,
    dpadQuarterTurns: Int,
    touchState: SharedMultiTouchState,
    hapticsEnabled: Boolean,
    onRawKey: (Int, Boolean) -> Unit,
    modifier: Modifier = Modifier,
) {
    val cs = MaterialTheme.colorScheme
    val haptics = LocalHapticFeedback.current
    val onRawKeyLatest by rememberUpdatedState(onRawKey)
    val hapticsLatest by rememberUpdatedState(hapticsEnabled)

    val hitboxes = remember(keymap, dpadQuarterTurns) { mutableStateMapOf<Int, Rect>() }
    var containerOrigin by remember { mutableStateOf(Offset.Zero) }

    fun hwFor(sc: Int): Int? = keymap.hwCodeForSc(sc)
    fun hwDpad(sc: Int): Int? = keymap.hwCodeForSc(rotateDpadSc(dpadQuarterTurns, sc))

    val up = hwDpad(ScCodes.UP)?.let { KeypadButtonSpec("up", "▲", null, it, KeyCapStyle.SOFT) }
    val down = hwDpad(ScCodes.DOWN)?.let { KeypadButtonSpec("down", "▼", null, it, KeyCapStyle.SOFT) }
    val left = hwDpad(ScCodes.LEFT)?.let { KeypadButtonSpec("left", "◀", null, it, KeyCapStyle.SOFT) }
    val right = hwDpad(ScCodes.RIGHT)?.let { KeypadButtonSpec("right", "▶", null, it, KeyCapStyle.SOFT) }
    val ok = hwFor(ScCodes.OK)?.let { KeypadButtonSpec("ok", "OK", null, it, KeyCapStyle.OK) }
    val lsoft = hwFor(ScCodes.LSOFT)?.let { KeypadButtonSpec("ls", "MENU", "LSOFT", it, KeyCapStyle.SOFT) }
    val rsoft = hwFor(ScCodes.RSOFT)?.let { KeypadButtonSpec("rs", "BACK", "RSOFT", it, KeyCapStyle.SOFT) }

    val deckShape = RoundedCornerShape(18.dp)
    val gap = 7.dp
    val corner = 13.dp

    Column(
        modifier = modifier
            .fillMaxHeight()
            .background(
                Brush.verticalGradient(
                    listOf(lerp(cs.surfaceContainer, cs.surfaceContainerHigh, 0.35f), cs.surfaceContainerLow)
                ),
                deckShape,
            )
            .border(1.dp, cs.outlineVariant.copy(alpha = 0.8f), deckShape)
            .padding(10.dp)
            .onGloballyPositioned { coords -> containerOrigin = coords.boundsInRoot().topLeft }
            .multiTouchZone(
                zoneId = "landscape_left",
                state = touchState,
                hitboxes = hitboxes,
                containerOriginProvider = { containerOrigin },
                keymap = keymap,
                dpadQuarterTurns = dpadQuarterTurns,
                hapticsEnabledProvider = { hapticsLatest },
                haptics = haptics,
                onRawKeyProvider = { onRawKeyLatest },
            ),
        verticalArrangement = Arrangement.spacedBy(gap),
    ) {
        // Sculpted 3×3 D-pad + OK cross filling most of the left deck.
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .weight(3.15f),
            verticalArrangement = Arrangement.spacedBy(gap),
        ) {
            Row(Modifier.fillMaxWidth().weight(1f), horizontalArrangement = Arrangement.spacedBy(gap)) {
                Spacer(Modifier.weight(1f))
                Box(Modifier.weight(1.2f).fillMaxHeight()) {
                    up?.let {
                        KeypadCap(it, touchState.heldCodes[it.hwCode] == true, corner, 18.sp, 12.sp, 9.sp, hitboxes, Modifier.fillMaxSize())
                    }
                }
                Spacer(Modifier.weight(1f))
            }
            Row(Modifier.fillMaxWidth().weight(1f), horizontalArrangement = Arrangement.spacedBy(gap)) {
                Box(Modifier.weight(1f).fillMaxHeight()) {
                    left?.let {
                        KeypadCap(it, touchState.heldCodes[it.hwCode] == true, corner, 18.sp, 12.sp, 9.sp, hitboxes, Modifier.fillMaxSize())
                    }
                }
                Box(Modifier.weight(1.2f).fillMaxHeight()) {
                    ok?.let {
                        KeypadCap(it, touchState.heldCodes[it.hwCode] == true, corner + 2.dp, 18.sp, 13.sp, 9.sp, hitboxes, Modifier.fillMaxSize())
                    }
                }
                Box(Modifier.weight(1f).fillMaxHeight()) {
                    right?.let {
                        KeypadCap(it, touchState.heldCodes[it.hwCode] == true, corner, 18.sp, 12.sp, 9.sp, hitboxes, Modifier.fillMaxSize())
                    }
                }
            }
            Row(Modifier.fillMaxWidth().weight(1f), horizontalArrangement = Arrangement.spacedBy(gap)) {
                Spacer(Modifier.weight(1f))
                Box(Modifier.weight(1.2f).fillMaxHeight()) {
                    down?.let {
                        KeypadCap(it, touchState.heldCodes[it.hwCode] == true, corner, 18.sp, 12.sp, 9.sp, hitboxes, Modifier.fillMaxSize())
                    }
                }
                Spacer(Modifier.weight(1f))
            }
        }

        // LSOFT (MENU) and RSOFT (BACK) side-by-side underneath the D-pad.
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .weight(0.95f),
            horizontalArrangement = Arrangement.spacedBy(gap),
        ) {
            Box(Modifier.weight(1f).fillMaxHeight()) {
                lsoft?.let {
                    KeypadCap(it, touchState.heldCodes[it.hwCode] == true, corner, 16.sp, 11.sp, 8.5.sp, hitboxes, Modifier.fillMaxSize())
                }
            }
            Box(Modifier.weight(1f).fillMaxHeight()) {
                rsoft?.let {
                    KeypadCap(it, touchState.heldCodes[it.hwCode] == true, corner, 16.sp, 11.sp, 8.5.sp, hitboxes, Modifier.fillMaxSize())
                }
            }
        }
    }
}

/* -------------------------------------------------------------------------- */
/* Landscape handheld RIGHT column (CALL / END + 3×4 numeric grid)            */
/* -------------------------------------------------------------------------- */

@Composable
fun LandscapeRightPad(
    keymap: KeymapData,
    dpadQuarterTurns: Int,
    touchState: SharedMultiTouchState,
    hapticsEnabled: Boolean,
    onRawKey: (Int, Boolean) -> Unit,
    modifier: Modifier = Modifier,
) {
    val cs = MaterialTheme.colorScheme
    val haptics = LocalHapticFeedback.current
    val onRawKeyLatest by rememberUpdatedState(onRawKey)
    val hapticsLatest by rememberUpdatedState(hapticsEnabled)

    val hitboxes = remember(keymap, dpadQuarterTurns) { mutableStateMapOf<Int, Rect>() }
    var containerOrigin by remember { mutableStateOf(Offset.Zero) }

    fun hwFor(sc: Int): Int? = keymap.hwCodeForSc(sc)

    val call = hwFor(ScCodes.CALL)?.let { KeypadButtonSpec("call", "CALL", null, it, KeyCapStyle.CALL) }
    val power = KeypadButtonSpec("end", "END", "PWR", NativeCore.KEY_POWER, KeyCapStyle.END)

    val deckShape = RoundedCornerShape(18.dp)
    val gap = 6.dp
    val corner = 12.dp

    Column(
        modifier = modifier
            .fillMaxHeight()
            .background(
                Brush.verticalGradient(
                    listOf(lerp(cs.surfaceContainer, cs.surfaceContainerHigh, 0.35f), cs.surfaceContainerLow)
                ),
                deckShape,
            )
            .border(1.dp, cs.outlineVariant.copy(alpha = 0.8f), deckShape)
            .padding(10.dp)
            .onGloballyPositioned { coords -> containerOrigin = coords.boundsInRoot().topLeft }
            .multiTouchZone(
                zoneId = "landscape_right",
                state = touchState,
                hitboxes = hitboxes,
                containerOriginProvider = { containerOrigin },
                keymap = keymap,
                dpadQuarterTurns = dpadQuarterTurns,
                hapticsEnabledProvider = { hapticsLatest },
                haptics = haptics,
                onRawKeyProvider = { onRawKeyLatest },
            ),
        verticalArrangement = Arrangement.spacedBy(gap),
    ) {
        // CALL / END side-by-side at top of the right deck for comfortable thumb reach.
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .weight(0.95f),
            horizontalArrangement = Arrangement.spacedBy(gap),
        ) {
            Box(Modifier.weight(1f).fillMaxHeight()) {
                call?.let {
                    KeypadCap(it, touchState.heldCodes[it.hwCode] == true, corner, 15.sp, 11.sp, 8.sp, hitboxes, Modifier.fillMaxSize())
                }
            }
            Box(Modifier.weight(1f).fillMaxHeight()) {
                KeypadCap(power, touchState.heldCodes[power.hwCode] == true, corner, 15.sp, 11.sp, 8.sp, hitboxes, Modifier.fillMaxSize())
            }
        }

        // Full 3×4 numeric grid evenly scaled to fill the remaining height.
        for (row in DigitRows) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f),
                horizontalArrangement = Arrangement.spacedBy(gap),
            ) {
                for ((digit, letters, sc) in row) {
                    val hw = hwFor(sc)
                    Box(Modifier.weight(1f).fillMaxHeight()) {
                        if (hw != null) {
                            KeypadCap(
                                spec = KeypadButtonSpec(digit, digit, letters, hw, KeyCapStyle.NORMAL),
                                pressed = touchState.heldCodes[hw] == true,
                                cornerRadius = corner,
                                digitFontSize = 17.sp,
                                labelFontSize = 11.sp,
                                subFontSize = 8.sp,
                                hitboxes = hitboxes,
                                modifier = Modifier.fillMaxSize(),
                            )
                        }
                    }
                }
            }
        }
    }
}

/* -------------------------------------------------------------------------- */
/* Shared tactile Material You keycap                                         */
/* -------------------------------------------------------------------------- */

@Composable
private fun KeypadCap(
    spec: KeypadButtonSpec,
    pressed: Boolean,
    cornerRadius: Dp,
    digitFontSize: TextUnit,
    labelFontSize: TextUnit,
    subFontSize: TextUnit,
    hitboxes: MutableMap<Int, Rect>,
    modifier: Modifier = Modifier,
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
        modifier = modifier
            .defaultMinSize(minWidth = 36.dp, minHeight = 30.dp)
            .graphicsLayer {
                scaleX = pressScale
                scaleY = pressScale
            }
            .background(Brush.verticalGradient(listOf(topColor, bottomColor)), shape)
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
                letterSpacing = if (spec.label.length == 1) 0.sp else 0.5.sp,
                lineHeight = if (spec.label.length == 1) digitFontSize else labelFontSize,
            )
            if (spec.subLabel != null) {
                Text(
                    text = spec.subLabel,
                    color = subColor,
                    fontSize = subFontSize,
                    fontWeight = FontWeight.Medium,
                    letterSpacing = 0.4.sp,
                    lineHeight = subFontSize,
                )
            }
        }
    }
}
