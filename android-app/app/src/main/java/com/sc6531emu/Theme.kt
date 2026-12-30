package com.sc6531emu

import android.os.Build
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext

/**
 * Fallback dark matte-graphite palette with `#3B82F6` blue accent for Android 11 and below
 * (or devices where Material You dynamic color is unavailable).
 */
private val FallbackDarkColorScheme = darkColorScheme(
    primary = Color(0xFF3B82F6),
    onPrimary = Color.White,
    primaryContainer = Color(0xFF1E3A6E),
    onPrimaryContainer = Color(0xFFDBEAFE),
    secondary = Color(0xFF7B93B8),
    onSecondary = Color(0xFF0E1726),
    secondaryContainer = Color(0xFF232C3B),
    onSecondaryContainer = Color(0xFFD6DFEC),
    tertiary = Color(0xFF56B881),
    onTertiary = Color(0xFF092114),
    background = Color(0xFF101318),
    onBackground = Color(0xFFE6E9EF),
    surface = Color(0xFF171A20),
    onSurface = Color(0xFFE6E9EF),
    surfaceVariant = Color(0xFF232833),
    onSurfaceVariant = Color(0xFF9AA5B6),
    surfaceContainerLowest = Color(0xFF0C0F13),
    surfaceContainerLow = Color(0xFF15181F),
    surfaceContainer = Color(0xFF1B1F27),
    surfaceContainerHigh = Color(0xFF222732),
    surfaceContainerHighest = Color(0xFF29303D),
    outline = Color(0xFF3A4252),
    outlineVariant = Color(0xFF262C36),
    error = Color(0xFFDC4C46),
    onError = Color.White,
    errorContainer = Color(0xFF3B1E20),
    onErrorContainer = Color(0xFFF6B6B1),
)

@Composable
fun Sc6531EmuTheme(content: @Composable () -> Unit) {
    val colorScheme = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        dynamicDarkColorScheme(LocalContext.current)
    } else {
        FallbackDarkColorScheme
    }

    MaterialTheme(
        colorScheme = colorScheme,
        content = content,
    )
}
