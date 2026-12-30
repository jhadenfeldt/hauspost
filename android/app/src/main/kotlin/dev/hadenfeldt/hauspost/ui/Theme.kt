package dev.hadenfeldt.hauspost.ui

import android.content.Context
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.hadenfeldt.hauspost.Brightness
import dev.hadenfeldt.hauspost.Look
import dev.hadenfeldt.hauspost.R
import dev.hadenfeldt.hauspost.Theme

/** The colors of the design in `design/screens/App-*.dc.html`. */
@Immutable
data class Palette(
    val dark: Boolean,
    val background: Color,
    /** Lies on the background: new mail, and the message that is read. */
    val raised: Color,
    /** The rim of what is raised. */
    val rim: Color,
    /** Lies in the background: what a switch slides in. */
    val well: Color,
    /** Slides in it. */
    val thumb: Color,
    val drawer: Color,
    val ink: Color,
    val faint: Color,
    val line: Color,
    val selected: Color,
    val button: Color,
    val accent: Color,
    val onAccent: Color,
    /** One for each [dev.hadenfeldt.hauspost.AccountColor]. */
    val accounts: List<Color>,
)

internal val Graphite = Palette(
    dark = true,
    background = Color(0xFF131518), raised = Color(0xFF212429), rim = Color(0xFF282B31), well = Color(0xFF1D2024), thumb = Color(0xFF343941), drawer = Color(0xFF1B1D21),
    ink = Color(0xFFECEEF1), faint = Color(0xFFA3A9B3), line = Color(0xFF30343B),
    selected = Color(0xFF343941), button = Color(0xFF2A2E34),
    accent = Color(0xFF8AB4F8), onAccent = Color(0xFF0F2342),
    accounts = listOf(
        Color(0xFF8AB4F8), Color(0xFFF0A562), Color(0xFF5CC9B4), Color(0xFFF19AC0),
        Color(0xFF81C995), Color(0xFFC7A6F7), Color(0xFFF28B82), Color(0xFFF2CF5B),
        Color(0xFF78D9EC), Color(0xFFB7D36A), Color(0xFFC9A58A), Color(0xFFB4BAC4),
    ),
)

internal val Light = Palette(
    dark = false,
    background = Color(0xFFECEFF3), raised = Color(0xFFFFFFFF), rim = Color(0xFFE3E6EB), well = Color(0xFFDFE3E9), thumb = Color(0xFFFFFFFF), drawer = Color(0xFFF8F9FB),
    ink = Color(0xFF1B1D21), faint = Color(0xFF59606B), line = Color(0xFFE0E3E9),
    selected = Color(0xFFD5DBE4), button = Color(0xFFE1E5EB),
    accent = Color(0xFF1F5FBF), onAccent = Color(0xFFFFFFFF),
    accounts = listOf(
        Color(0xFF1F5FBF), Color(0xFFAB4B08), Color(0xFF0C7566), Color(0xFFA83268),
        Color(0xFF256F2A), Color(0xFF7B3FC4), Color(0xFFC5221F), Color(0xFF7D5B00),
        Color(0xFF096C83), Color(0xFF526800), Color(0xFF7A5540), Color(0xFF5A6270),
    ),
)

val LocalPalette = staticCompositionLocalOf { Graphite }

/** For what takes mail or an account away. */
val Palette.danger get() = if (dark) Color(0xFFF28B82) else Color(0xFFB3261E)

/** Between ink and faint, for names in mail that has been read. */
val Palette.soft get() = lerp(ink, faint, .4f)

/** Gives a palette that has only one ground its raised and its sunken one. */
private fun Palette.layered() =
    if (dark) copy(
        background = lerp(background, Color.Black, .28f), raised = lerp(background, ink, .03f), rim = lerp(background, ink, .065f), well = lerp(background, Color.Black, .1f), thumb = lerp(background, ink, .13f),
    ) else copy(
        background = lerp(background, button, .6f), raised = lerp(background, Color.White, .6f), rim = line, well = lerp(button, ink, .035f), thumb = lerp(background, Color.White, .6f), button = lerp(button, ink, .03f),
    )

fun Palette.account(index: Int) = accounts[index % accounts.size]

/** The accounts keep their colors in every theme, so that they stay easy to tell. */
internal fun paletteOf(theme: Theme, dark: Boolean, context: Context): Palette {
    val palette = ownPalette(theme, dark, context)
    return when (theme) {
        Theme.Graphite -> palette
        Theme.MaterialYou -> palette // Android has shades for all of them.
        // Lines instead of shades.
        Theme.HighContrast -> palette.copy(raised = palette.background, rim = palette.line, well = palette.button, thumb = palette.selected)
        else -> palette.layered()
    }
}

private fun ownPalette(theme: Theme, dark: Boolean, context: Context): Palette = when (theme) {
    Theme.MaterialYou -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) fromWallpaper(dark, context) else ownPalette(Theme.Graphite, dark, context)
    Theme.Graphite -> if (dark) Graphite else Light
    Theme.Paper -> if (dark) Graphite.copy(
        background = Color(0xFF221D17), drawer = Color(0xFF1A1611), ink = Color(0xFFEFE6D6), faint = Color(0xFFB3A690), line = Color(0xFF3A3228),
        selected = Color(0xFF46371F), button = Color(0xFF312A21), accent = Color(0xFFE5B071), onAccent = Color(0xFF36200A),
    ) else Light.copy(
        background = Color(0xFFFBF6EA), drawer = Color(0xFFF2EAD8), ink = Color(0xFF2B241A), faint = Color(0xFF6B5F4C), line = Color(0xFFE2D7C0),
        selected = Color(0xFFECDCBC), button = Color(0xFFEFE6D2), accent = Color(0xFF8A4B14), onAccent = Color(0xFFFFFFFF),
    )
    Theme.Fjord -> if (dark) Graphite.copy(
        background = Color(0xFF222B36), drawer = Color(0xFF1B232D), ink = Color(0xFFE3EAF1), faint = Color(0xFFA2B0BF), line = Color(0xFF35414F),
        selected = Color(0xFF2F4A5C), button = Color(0xFF2F3A47), accent = Color(0xFF88C8DE), onAccent = Color(0xFF0A2B38),
    ) else Light.copy(
        background = Color(0xFFF4F7FA), drawer = Color(0xFFE6ECF2), ink = Color(0xFF1F2A36), faint = Color(0xFF536272), line = Color(0xFFD5DDE6),
        selected = Color(0xFFD0E2EE), button = Color(0xFFE2E9F0), accent = Color(0xFF1B6484), onAccent = Color(0xFFFFFFFF),
    )
    Theme.Moss -> if (dark) Graphite.copy(
        background = Color(0xFF1A211A), drawer = Color(0xFF131913), ink = Color(0xFFE4EBE0), faint = Color(0xFFA2B09C), line = Color(0xFF2D372C),
        selected = Color(0xFF2C4329), button = Color(0xFF273026), accent = Color(0xFF9BD188), onAccent = Color(0xFF10300A),
    ) else Light.copy(
        background = Color(0xFFF7FAF4), drawer = Color(0xFFE8F0E2), ink = Color(0xFF1C261B), faint = Color(0xFF55634F), line = Color(0xFFD7E1D0),
        selected = Color(0xFFD3E6C8), button = Color(0xFFE6EEE0), accent = Color(0xFF35692B), onAccent = Color(0xFFFFFFFF),
    )
    Theme.Plum -> if (dark) Graphite.copy(
        background = Color(0xFF231B24), drawer = Color(0xFF1A141B), ink = Color(0xFFEEE4ED), faint = Color(0xFFB5A3B3), line = Color(0xFF3A2E3B),
        selected = Color(0xFF4A2F49), button = Color(0xFF322733), accent = Color(0xFFEBA6DA), onAccent = Color(0xFF3F0F35),
    ) else Light.copy(
        background = Color(0xFFFCF7FB), drawer = Color(0xFFF3E8F1), ink = Color(0xFF2A1C28), faint = Color(0xFF6B5866), line = Color(0xFFE6D7E3),
        selected = Color(0xFFEFD5EA), button = Color(0xFFF0E4EE), accent = Color(0xFF8C3179), onAccent = Color(0xFFFFFFFF),
    )
    Theme.Postgelb -> if (dark) Graphite.copy(
        background = Color(0xFF1D1B15), drawer = Color(0xFF15130E), ink = Color(0xFFF0ECDF), faint = Color(0xFFB2AB96), line = Color(0xFF35322A),
        selected = Color(0xFF4A3D0C), button = Color(0xFF2C2921), accent = Color(0xFFFFCC00), onAccent = Color(0xFF2B2200),
    ) else Light.copy(
        background = Color(0xFFFFFFFF), drawer = Color(0xFFFFF3BF), ink = Color(0xFF1E1B10), faint = Color(0xFF635D49), line = Color(0xFFE9E3CC),
        selected = Color(0xFFFFE070), button = Color(0xFFF5EFD9), accent = Color(0xFF705600), onAccent = Color(0xFFFFFFFF),
    )
    Theme.HighContrast -> if (dark) Graphite.copy(
        background = Color(0xFF000000), drawer = Color(0xFF000000), ink = Color(0xFFFFFFFF), faint = Color(0xFFDCDCDC), line = Color(0xFF8C8C8C),
        selected = Color(0xFF173A78), button = Color(0xFF242424), accent = Color(0xFFA9CCFF), onAccent = Color(0xFF001A40),
    ) else Light.copy(
        background = Color(0xFFFFFFFF), drawer = Color(0xFFFFFFFF), ink = Color(0xFF000000), faint = Color(0xFF303030), line = Color(0xFF6E6E6E),
        selected = Color(0xFFCFE0FF), button = Color(0xFFE6E6E6), accent = Color(0xFF003A9E), onAccent = Color(0xFFFFFFFF),
    )
}

@RequiresApi(Build.VERSION_CODES.S)
private fun fromWallpaper(dark: Boolean, context: Context): Palette {
    val colors = if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
    return (if (dark) Graphite else Light).copy(
        background = if (dark) colors.surfaceContainerLowest else colors.surfaceContainer, drawer = colors.surfaceContainerLow,
        raised = if (dark) colors.surfaceContainer else colors.surfaceContainerLowest, rim = if (dark) colors.surfaceContainerHigh else colors.surfaceContainerHighest,
        well = if (dark) colors.surfaceContainerLow else colors.surfaceContainerHighest, thumb = if (dark) colors.surfaceContainerHighest else colors.surfaceContainerLowest,
        ink = colors.onSurface, faint = colors.onSurfaceVariant, line = colors.outlineVariant,
        selected = colors.secondaryContainer, button = if (dark) colors.surfaceContainerHigh else colors.surfaceContainerHighest, accent = colors.primary, onAccent = colors.onPrimary,
    )
}

@Composable
fun Look.isDark() = when (brightness) {
    Brightness.System -> isSystemInDarkTheme()
    Brightness.Light -> false
    Brightness.Dark -> true
}

/** Black where there is nothing. What lies on it stays in sight. */
internal fun Palette.blackened() = copy(background = Color.Black, drawer = Color.Black, raised = lerp(Color.Black, raised, .75f), well = lerp(Color.Black, raised, .85f))

/** Read again when Android changes something, such as the wallpaper. */
@Composable
fun Look.palette(): Palette {
    val dark = isDark()
    val context = LocalContext.current
    return remember(this, dark, LocalConfiguration.current) {
        paletteOf(theme, dark, context).let { if (dark && black) it.blackened() else it }
    }
}

@Composable
fun HauspostTheme(dark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) =
    HauspostTheme(Look(brightness = if (dark) Brightness.Dark else Brightness.Light), content)

@Composable
fun HauspostTheme(look: Look, content: @Composable () -> Unit) {
    val palette = look.palette()
    val base = if (palette.dark) darkColorScheme() else lightColorScheme()
    val scheme = base.copy(
        primary = palette.accent, onPrimary = palette.onAccent,
        background = palette.background, onBackground = palette.ink,
        surface = palette.background, onSurface = palette.ink, onSurfaceVariant = palette.faint,
        error = palette.danger, surfaceContainerHigh = palette.button, surfaceContainerHighest = palette.button,
        secondaryContainer = palette.selected, onSecondaryContainer = palette.ink,
        // Of the time picker.
        primaryContainer = palette.selected, onPrimaryContainer = palette.ink, tertiaryContainer = palette.selected, onTertiaryContainer = palette.ink,
        outline = palette.faint, outlineVariant = palette.line,
    )
    MaterialTheme(scheme, typography = Letters) {
        CompositionLocalProvider(
            LocalPalette provides palette,
            LocalContentColor provides palette.ink,
            LocalTextStyle provides TextStyle(fontFamily = Geist, fontSize = 15.sp, lineHeight = 21.sp, fontFeatureSettings = EvenFigures),
            content = content,
        )
    }
}

val Strong = FontWeight(650)

/** For the sender and the subject of what is new or open. */
val Strongest = FontWeight(680)

/** For names, and for words that can be tapped. */
val Firm = FontWeight(550)

/** One file with every weight. Letters it does not have come from the phone's own font. */
@OptIn(ExperimentalTextApi::class)
private val Geist = FontFamily(listOf(400, 500, 550, 600, 650, 680, 700).map { Font(R.font.geist, FontWeight(it), variationSettings = FontVariation.Settings(FontVariation.weight(it))) })

private val Letters = Typography().run {
    fun TextStyle.own() = copy(fontFamily = Geist)
    Typography(
        displayLarge.own(), displayMedium.own(), displaySmall.own(), headlineLarge.own(), headlineMedium.own(), headlineSmall.own(), titleLarge.own(), titleMedium.own(),
        titleSmall.own(), bodyLarge.own(), bodyMedium.own(), bodySmall.own(), labelLarge.own(), labelMedium.own(), labelSmall.own(),
    )
}

/** Figures of equal width, so that times and numbers stand in straight columns. */
const val EvenFigures = "tnum"

/** Where everything that is read begins and ends. */
val Edge = 20.dp

/** Where sheets, switches and buttons that go across the screen begin and end. */
val Rim = 8.dp

val SheetCorner = 20.dp

/** A piece of a raised sheet that goes on in the pieces above and below, unless it is the [first] or the [last]. */
@Composable
fun Modifier.sheet(first: Boolean = true, last: Boolean = true): Modifier {
    val palette = LocalPalette.current
    val top = if (first) SheetCorner else 0.dp
    val bottom = if (last) SheetCorner else 0.dp
    return padding(horizontal = Rim).clip(RoundedCornerShape(top, top, bottom, bottom)).background(palette.raised).drawWithContent {
        drawContent()
        // The whole outline, of which only this piece is seen.
        val corner = SheetCorner.toPx()
        val line = 1.dp.toPx()
        val above = if (first) 0f else corner * 2
        val below = if (last) 0f else corner * 2
        drawRoundRect(
            palette.rim, Offset(line / 2, line / 2 - above), Size(size.width - line, size.height - line + above + below),
            CornerRadius(corner - line / 2), Stroke(line),
        )
    }
}

object Icons {
    val Menu = icon("M4 7h16M4 12h16M4 17h16")
    val Back = icon("M15 5l-7 7 7 7")
    val Archive = icon("M4 5h16v4H4zM5.5 9v10h13V9M10 13h4")
    val Delete = icon("M5 7h14M9 7V4.5h6V7M7 7l1 13h8l1-13")
    val Inbox = icon("M4 13l2.5-8h11L20 13v6H4zM4 13h5l1 2.5h4l1-2.5h5")
    val Check = icon("M5 12.5l4.5 4.5L19 7.5")
    val AllRead = icon("M2.500 12.500l4.500 4.500L16 8M12.500 16l1 1L22 8.500")
    val Plus = icon("M12 5v14M5 12h14")
    val Close = icon("M6 6l12 12M18 6L6 18")
    val Pen = icon("M4 20l1-4.5L16 4.5l3.5 3.5L8.5 19zM13.5 7l3.5 3.5", 2f)
    val Reply = icon("M10 6l-6 5.5 6 5.5v-3.5c5 0 8 1.5 10 5 0-6-3.5-9.5-10-9.5z")
    val ReplyAll = icon("M13 6l-6 5.5 6 5.5v-3.5c4 0 6.5 1.5 8 5 0-6-2.5-9.5-8-9.5zM8 6l-6 5.5 6 5.5")
    val PassOn = icon("M14 6l6 5.5-6 5.5v-3.5c-5 0-8 1.5-10 5 0-6 3.5-9.5 10-9.5z")
    val Down = icon("M6 9.5l6 6 6-6")
    val Up = icon("M6 14.5l6-6 6 6")
    val Sent = icon("M4 11.500L20 4l-6.500 16-3-6.500zM10.500 13.500L20 4")
    val Folder = icon("M4 6h6l2 2.500h8V19H4z")
    val Move = icon("M4 8.500h14M14 4.500l4 4-4 4M20 15.500H6M10 11.500l-4 4 4 4")
    val Forward = icon("M9 5l7 7-7 7")
    val Draft = icon("M6 3.5h8l4 4v13H6zM14 3.5v4h4M9 12h6M9 16h4")
    val Spam = icon("M8.5 3.5h7l5 5v7l-5 5h-7l-5-5v-7zM12 8v4.5M12 15.8v.2")
    val Warning = icon("M12 4.5l8.500 15h-17zM12 10.500v4M12 17v.1")
    val Browser = icon("M10 5H5v14h14v-5M13.500 4.500h6v6M19.500 4.500l-9 9")
    val Unread = icon("M4 6h16v12.500H4zM4 7l8 6 8-6")
    val Clock = icon("M12 4a8 8 0 1 0 .01 0zM12 7.500V12l3.200 2")
    val More = icon("M12 5v.1M12 12v.1M12 19v.1", 2.4f)
    val Keyboard = icon("M3.500 6.500h17v11h-17zM7 10v.1M10.300 10v.1M13.700 10v.1M17 10v.1M8.500 14h7")
    val Settings = icon("M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4")
    val Look = icon("M12 4a8 8 0 1 0 .01 0zM12 4v16M12 8.500l5-2M12 13l7.500-3M12 17.500l6.500-2.500")
    val Bell = icon("M6 16.500v-6a6 6 0 0 1 12 0v6l1.500 1.500h-15zM10 20.500h4")
    val Person = icon("M12 4.500a3.750 3.750 0 1 0 .01 0zM4.500 20c.5-4 3.500-6 7.500-6s7 2 7.500 6")
    val Search = icon("M11 4.500a6.500 6.500 0 1 0 .01 0zM16 16l4.500 4.500")
    val Save = icon("M12 4v11M7 10.500l5 5 5-5M5 20h14")
    val Bold = icon("M8 5h5a3.500 3.500 0 0 1 0 7H8zM8 12h6a3.500 3.500 0 0 1 0 7H8z", 2.4f)
    val Italic = icon("M10.500 5h6.500M7 19h6.500M14 5l-4 14")
    val Underline = icon("M7 4.500v6.500a5 5 0 0 0 10 0V4.500M6 20h12")
    val Bullets = icon("M9.500 7h10.500M9.500 12h10.500M9.500 17h10.500M5 7v.1M5 12v.1M5 17v.1", 2f)
    val Numbers = icon("M11 7h9M11 12h9M11 17h9M4.200 6l1.500-1v5M4 14.800a1.500 1.500 0 1 1 2.500 1.200L4 19h3")
    val Link = icon("M10.500 8l1.800-1.800a3.700 3.700 0 0 1 5.300 5.300L15.800 13.300M13.500 16l-1.800 1.800a3.700 3.700 0 0 1-5.300-5.300L8.200 10.700M9.800 14.200l4.400-4.400")
    val Clip = icon("M18 11l-6.5 6.5a3.5 3.5 0 0 1-5-5L13.500 5.500a2.300 2.300 0 0 1 3.300 3.300L10 15.500")

    private fun icon(path: String, width: Float = 1.7f) = ImageVector.Builder(defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f)
        .addPath(
            addPathNodes(path),
            stroke = SolidColor(Color.Black), strokeLineWidth = width,
            strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round,
        )
        .build()
}

@Composable
fun Glyph(icon: ImageVector, description: String?, modifier: Modifier = Modifier, tint: Color = LocalContentColor.current) =
    Icon(icon, description, modifier.size(20.dp), tint)
