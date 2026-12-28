package dev.hadenfeldt.hauspost.ui

import android.text.format.DateFormat
import android.view.HapticFeedbackConstants
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.hadenfeldt.hauspost.R
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.exp
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull

/** A place in a list to scroll to, up to the next one. */
data class ScrollMark(val label: String, /** The row in the list. */ val first: Int)

/** Days for a week, then months for a year, then years. Only those that have something. [times] go from new to old. */
fun dateMarks(times: List<Long>, above: Int, today: LocalDate, todayLabel: String, yesterdayLabel: String, zone: ZoneId = ZoneId.systemDefault()): List<ScrollMark> {
    fun format(skeleton: String) = DateTimeFormatter.ofPattern(DateFormat.getBestDateTimePattern(Locale.getDefault(), skeleton))
    val (weekday, month) = listOf("EEE", "MMM").map(::format)
    // Each begins where the one before it ends.
    val parts = buildList {
        add(todayLabel to today)
        add(yesterdayLabel to today.minusDays(1))
        for (days in 2L..6L) today.minusDays(days).let { add(it.format(weekday) to it) }
        val thisMonth = today.minusDays(6).withDayOfMonth(1)
        for (months in 0L..11L) thisMonth.minusMonths(months).let { add(it.format(month) to it) }
        if (times.isNotEmpty()) {
            val oldest = java.time.Instant.ofEpochSecond(times.last()).atZone(zone).year
            for (year in last().second.minusDays(1).year downTo oldest) add("$year" to LocalDate.of(year, 1, 1))
        }
    }
    val marks = mutableListOf<ScrollMark>()
    var from = 0
    for ((label, begins) in parts) {
        if (from == times.size) break
        val second = begins.atStartOfDay(zone).toEpochSecond()
        // The first one that is older.
        val until = times.binarySearch { if (it >= second) -1 else 1 }.let { -it - 1 }
        if (until > from) marks += ScrollMark(label, above + from)
        from = maxOf(from, until)
    }
    return marks
}

@Composable
internal fun rememberDateMarks(): (List<Long>, Int) -> List<ScrollMark> {
    val (today, yesterday) = stringResource(R.string.today) to stringResource(R.string.yesterday)
    return { times, above -> dateMarks(times, above, LocalDate.now(), today, yesterday) }
}

@Stable
class FastScrollState(val list: LazyListState) {
    /** Where the finger is on the strip, in pixels. */
    internal var finger by mutableFloatStateOf(0f)
    /** A finger is on the strip. */
    var held by mutableStateOf(false)
        internal set
    /** Shows for a while after scrolling. */
    var visible by mutableStateOf(false)
        internal set
    /** The row to go to, which may have to be loaded first. */
    internal var wanted by mutableStateOf<Int?>(null)
}

@Composable
fun rememberFastScroll(list: LazyListState): FastScrollState {
    val state = remember(list) { FastScrollState(list) }
    val busy = list.isScrollInProgress || state.held || state.wanted != null
    LaunchedEffect(state, busy) {
        if (!busy) delay(1500)
        state.visible = busy
    }
    return state
}

private val Strip = 24.dp

/**
 * Marks at the edge of a list, along which a finger goes through all of it. They fan out around the finger.
 * [end] is where the list would end with everything loaded, and [loaded] where it does now.
 */
@Composable
fun FastScroll(
    state: FastScrollState, marks: List<ScrollMark>, end: Int, loaded: Int,
    /** For the marks, not the list. */
    modifier: Modifier = Modifier,
    /** Loads the list up to this row. */
    onNeed: suspend (Int) -> Unit = {},
    content: @Composable () -> Unit,
) {
    val palette = LocalPalette.current
    val view = LocalView.current
    // With fewer there is nothing to skip.
    val useful = marks.size >= 3 && end >= 30
    val now by rememberUpdatedState(if (useful) marks to end else null)
    val need by rememberUpdatedState(onNeed)
    val last by rememberUpdatedState(loaded)
    val shown by animateFloatAsState(if (state.visible && useful) 1f else 0f, label = "marks")
    val fan by animateFloatAsState(if (state.held && useful) 1f else 0f, label = "fan")
    val measurer = rememberTextMeasurer()
    val style = TextStyle(fontSize = 13.sp, fontWeight = FontWeight.Medium)
    val current by remember(state, marks) { derivedStateOf { marks.indexOfLast { it.first <= state.list.firstVisibleItemIndex }.coerceAtLeast(0) } }
    var height by remember { mutableFloatStateOf(1f) }
    val held = markAt(state.finger, height, marks.size)

    if (state.held) LaunchedEffect(marks.getOrNull(held.toInt())?.label) { view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK) }
    LaunchedEffect(state.wanted, loaded) {
        val wanted = state.wanted ?: return@LaunchedEffect
        if (wanted >= loaded) {
            delay(80) // not for everything the finger passes
            need(wanted)
            // It is in the list a moment later. Starts again when it is, unless less came than there was before.
            withTimeoutOrNull(500) { snapshotFlow { last }.first { it > wanted } }
        }
        state.list.scrollToItem(wanted.coerceIn(0, maxOf(last - 1, 0)))
        state.wanted = null
    }

    Box(
        Modifier.pointerInput(state) {
            awaitEachGesture {
                // Before the list and its rows, which get everything that does not begin on the strip and go along it.
                val down = awaitFirstDown(requireUnconsumed = false, PointerEventPass.Initial)
                if (!state.held) state.wanted = null
                if (!state.visible || now == null || down.position.x < size.width - Strip.toPx() || down.position.y > height) return@awaitEachGesture
                try {
                    while (true) {
                        val change = awaitPointerEvent(PointerEventPass.Initial).changes.find { it.id == down.id } ?: break
                        if (!change.pressed) break
                        val moved = change.position - down.position
                        if (!state.held) {
                            if (abs(moved.x) > viewConfiguration.touchSlop && abs(moved.x) > abs(moved.y)) break
                            if (abs(moved.y) <= viewConfiguration.touchSlop) continue
                            state.held = true
                        }
                        change.consume()
                        state.finger = change.position.y
                        now?.let { (marks, end) -> state.wanted = rowAt(markAt(state.finger, height, marks.size), marks, end) }
                    }
                } finally {
                    state.held = false
                }
            }
        },
    ) {
        content()
        // Outside of what it draws, so that nothing is drawn again for it while the list moves.
        if (shown > 0f) Canvas(modifier.fillMaxSize()) {
            height = size.height
            if (fan > 0f) drawRect(Brush.horizontalGradient(listOf(palette.background.copy(alpha = 0f), palette.background.copy(alpha = .94f * fan)), size.width - 220.dp.toPx(), size.width - 60.dp.toPx()))
            val step = stepOf(size.height, marks.size)
            // In a low window not every label fits.
            val every = ceil(17.dp.toPx() / step).toInt().coerceAtLeast(1)
            marks.forEachIndexed { i, mark ->
                val y = topOf(size.height, marks.size) + step * (i + .5f)
                val here = if (state.held) held.toInt() else current
                if (fan < 1f) {
                    val long = if (i == here) 9.dp else 5.dp
                    drawRoundRect(
                        (if (i == here) palette.accent else palette.faint).copy(alpha = shown * (1 - fan)), Offset(size.width - long.toPx() - 3.dp.toPx(), y - 1.dp.toPx()),
                        Size(long.toPx(), 2.dp.toPx()), CornerRadius(1.dp.toPx()),
                    )
                }
                if (fan > 0f && (i == here || i % every == 0 && abs(i - here) >= every)) {
                    val near = exp(-((y - state.finger) / 52.dp.toPx()).let { it * it }) * fan
                    label(measurer.measure(mark.label, style), y, near, lerp(palette.faint, palette.ink, near).let { if (i == here) palette.accent else it }.copy(alpha = fan))
                }
            }
        }
    }
}

/** Larger and further away from the edge the nearer it is to the finger, which would cover it. */
private fun DrawScope.label(text: TextLayoutResult, y: Float, near: Float, color: Color) {
    val right = size.width - 8.dp.toPx() - 64.dp.toPx() * near
    withTransform({ scale(1 + .7f * near, 1 + .7f * near, Offset(right, y)) }) {
        drawText(text, color, Offset(right - text.size.width, y - text.size.height / 2f))
    }
}

/** A few marks stay together in the middle. */
private fun stepOf(height: Float, marks: Int) = minOf(height / marks.coerceAtLeast(1), height / 10)

private fun topOf(height: Float, marks: Int) = (height - stepOf(height, marks) * marks) / 2

/** The mark at this height, and how far it is through it. */
internal fun markAt(y: Float, height: Float, marks: Int) = ((y - topOf(height, marks)) / stepOf(height, marks)).coerceIn(0f, maxOf(marks - .001f, 0f))

/** The row for a place between two marks. */
internal fun rowAt(place: Float, marks: List<ScrollMark>, end: Int): Int {
    val mark = marks[place.toInt()]
    val next = marks.getOrNull(place.toInt() + 1)?.first ?: end
    return mark.first + ((next - mark.first) * (place - place.toInt())).toInt()
}
