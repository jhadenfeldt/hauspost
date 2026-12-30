package dev.hadenfeldt.hauspost.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import uniffi.hauspost.InboxRow

/**
 * A mail grows out of its row into a page, and goes back to where its row is by then: from New to Seen.
 * Only a sheet moves. The page fades in on it, so that nothing of it has to be laid out more than once.
 */
class Opening(
    /** From 0, a row, to 1, a page. Read while drawing. */
    val progress: () -> Float = { 1f },
    /** Where the row is. Null when it is not on the screen. */
    val row: () -> Rect? = { null },
)

val LocalOpening = staticCompositionLocalOf { Opening() }

/** Where the rows on the screen are. */
class Rows {
    private val places = mutableMapOf<String, LayoutCoordinates>()

    fun put(account: Long, thread: String, at: LayoutCoordinates) {
        if (places.size > 200) places.values.removeAll { !it.isAttached }
        places["$account $thread"] = at
    }

    fun find(account: Long, thread: String) =
        places["$account $thread"]?.takeIf { it.isAttached }?.boundsInRoot()?.takeIf { it.width > 0 && it.height > 0 }
}

val LocalRows = staticCompositionLocalOf { Rows() }

/** Remembers where it is, for [Opening]. */
fun Modifier.isRow(row: InboxRow) = composed {
    val rows = LocalRows.current
    onPlaced { rows.put(row.account, row.thread, it) }
}

/** What stands on the page. Comes when there is room for it. */
fun Modifier.onPage(opening: Opening, moves: Boolean = false) = graphicsLayer {
    val shown = ((opening.progress() - .35f) / .65f).coerceIn(0f, 1f)
    alpha = shown
    if (moves) translationY = (1 - shown) * 12.dp.toPx()
}

/** The ground of the page, over the list. */
fun Modifier.pageGround(opening: Opening, palette: Palette) =
    drawBehind { drawRect(palette.background, alpha = (opening.progress() * 1.8f).coerceAtMost(1f)) }

/** The sheet, on its way from the row to all of this. */
fun Modifier.growingSheet(opening: Opening, palette: Palette) = composed {
    val here = remember { arrayOfNulls<LayoutCoordinates>(1) }
    onPlaced { here[0] = it }.drawWithContent {
        val progress = opening.progress()
        val page = Rect(0f, 0f, size.width, size.height)
        val row = if (progress < 1f) here[0]?.takeIf { it.isAttached }?.let { me -> opening.row()?.translate(-me.boundsInRoot().topLeft) } else null
        val at = if (row != null) lerp(row, page, progress) else page
        // At the row it dissolves. Without a row it only appears.
        val alpha = if (row != null) (progress / .12f).coerceAtMost(1f) else progress
        val corner = CornerRadius(SheetCorner.toPx())
        drawRoundRect(palette.raised, at.topLeft, at.size, corner, alpha = alpha)
        drawRoundRect(palette.rim, at.topLeft, at.size, corner, Stroke(1.dp.toPx()), alpha)
        // The words stay on the sheet.
        if (progress < 1f) clipPath(Path().apply { addRoundRect(RoundRect(at, corner)) }) { this@drawWithContent.drawContent() } else drawContent()
    }
}

/** While one page takes the place of another, only the one that stays can be read out and touched. */
@Composable
fun Layer(stays: Boolean, content: @Composable () -> Unit) =
    Box(if (stays) Modifier.fillMaxSize() else Modifier.fillMaxSize().clearAndSetSemantics {}.untouchable()) { content() }

private fun Modifier.untouchable() = pointerInput(Unit) {
    awaitPointerEventScope { while (true) awaitPointerEvent(PointerEventPass.Initial).changes.forEach { it.consume() } }
}
