package dev.hadenfeldt.hauspost.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The colors of the design in `design/screens/App-*.dc.html`. */
@Immutable
data class Palette(
    val dark: Boolean,
    val background: Color,
    val drawer: Color,
    val ink: Color,
    val faint: Color,
    val line: Color,
    val selected: Color,
    val button: Color,
    val accent: Color,
    val onAccent: Color,
    val accounts: List<Color>,
)

private val Graphite = Palette(
    dark = true,
    background = Color(0xFF1C1E22), drawer = Color(0xFF15171A),
    ink = Color(0xFFE8EAED), faint = Color(0xFFA3A9B3), line = Color(0xFF2E3137),
    selected = Color(0xFF2B3547), button = Color(0xFF2A2D33),
    accent = Color(0xFF8AB4F8), onAccent = Color(0xFF0F2342),
    accounts = listOf(Color(0xFF8AB4F8), Color(0xFFF0A562), Color(0xFF5CC9B4), Color(0xFFF19AC0)),
)

private val Light = Palette(
    dark = false,
    background = Color(0xFFFFFFFF), drawer = Color(0xFFF1F3F7),
    ink = Color(0xFF1B1D21), faint = Color(0xFF5F6570), line = Color(0xFFE3E5E9),
    selected = Color(0xFFE2EAF7), button = Color(0xFFEDEFF2),
    accent = Color(0xFF1F5FBF), onAccent = Color(0xFFFFFFFF),
    accounts = listOf(Color(0xFF1F5FBF), Color(0xFFB4500B), Color(0xFF0C7566), Color(0xFFA83268)),
)

val LocalPalette = staticCompositionLocalOf { Graphite }

fun Palette.account(index: Int) = accounts[index % accounts.size]

@Composable
fun HauspostTheme(dark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
    val palette = if (dark) Graphite else Light
    val base = if (dark) darkColorScheme() else lightColorScheme()
    val scheme = base.copy(
        primary = palette.accent, onPrimary = palette.onAccent,
        background = palette.background, onBackground = palette.ink,
        surface = palette.background, onSurface = palette.ink, onSurfaceVariant = palette.faint,
        surfaceContainerHigh = palette.button, outline = palette.faint, outlineVariant = palette.line,
    )
    MaterialTheme(scheme) {
        CompositionLocalProvider(
            LocalPalette provides palette,
            LocalContentColor provides palette.ink,
            LocalTextStyle provides TextStyle(fontSize = 15.sp, lineHeight = 21.sp),
            content = content,
        )
    }
}

val Strong = FontWeight(650)

object Icons {
    val Menu = icon("M4 7h16M4 12h16M4 17h16")
    val Back = icon("M15 5l-7 7 7 7")
    val Archive = icon("M4 5h16v4H4zM5.5 9v10h13V9M10 13h4")
    val Delete = icon("M5 7h14M9 7V4.5h6V7M7 7l1 13h8l1-13")
    val Inbox = icon("M4 13l2.5-8h11L20 13v6H4zM4 13h5l1 2.5h4l1-2.5h5")
    val Check = icon("M5 12.5l4.5 4.5L19 7.5")
    val Plus = icon("M12 5v14M5 12h14")
    val Close = icon("M6 6l12 12M18 6L6 18")
    val Pen = icon("M4 20l1-4.5L16 4.5l3.5 3.5L8.5 19zM13.5 7l3.5 3.5")
    val Reply = icon("M10 6l-6 5.5 6 5.5v-3.5c5 0 8 1.5 10 5 0-6-3.5-9.5-10-9.5z")
    val ReplyAll = icon("M13 6l-6 5.5 6 5.5v-3.5c4 0 6.5 1.5 8 5 0-6-2.5-9.5-8-9.5zM8 6l-6 5.5 6 5.5")
    val Down = icon("M6 9.5l6 6 6-6")
    val Draft = icon("M6 3.5h8l4 4v13H6zM14 3.5v4h4M9 12h6M9 16h4")
    val Spam = icon("M8.5 3.5h7l5 5v7l-5 5h-7l-5-5v-7zM12 8v4.5M12 15.8v.2")
    val Bell = icon("M6 16.5v-5.5a6 6 0 0 1 12 0v5.5l1.5 1.500h-15zM10 20.500h4M12 5v-1.500")
    val Clip = icon("M18 11l-6.5 6.5a3.5 3.5 0 0 1-5-5L13.500 5.500a2.300 2.300 0 0 1 3.300 3.300L10 15.500")

    private fun icon(path: String) = ImageVector.Builder(defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f)
        .addPath(
            addPathNodes(path),
            stroke = SolidColor(Color.Black), strokeLineWidth = 1.7f,
            strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round,
        )
        .build()
}

@Composable
fun Glyph(icon: ImageVector, description: String?, modifier: Modifier = Modifier, tint: Color = LocalContentColor.current) =
    Icon(icon, description, modifier.size(20.dp), tint)
