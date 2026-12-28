package dev.hadenfeldt.hauspost

import androidx.compose.ui.text.TextRange
import uniffi.hauspost.Span
import uniffi.hauspost.Style

/**
 * A text with its formatting while it is being written. Every change gives a new one.
 *
 * Lists are part of the text: lines that begin with "• " or with "1. ", "2. " and so on.
 */
data class Formatted(val text: String, val styles: List<Span>, val selection: TextRange) {
    /** Puts [with] in place of a part, and moves all that comes after it. */
    fun replace(from: Int, to: Int, with: String): Formatted {
        val moved = with.length - (to - from)
        val behind = from + with.length
        fun Span.start() = start.toInt().let { if (it < from || it == from && to > from) it else if (it >= to) it + moved else behind }
        fun Span.end() = this.end.toInt().let {
            when {
                it > to || it == to && to > from -> it + moved
                // What is written right behind bold text is bold too. A link ends where it ends.
                it == from && to == from && style !is Style.Link -> behind
                else -> it.coerceAtMost(from)
            }
        }
        fun place(at: Int) = if (at < from) at else if (at >= to) at + moved else behind
        return Formatted(
            text.replaceRange(from, to, with),
            styles.map { span(it.start(), it.end(), it.style) }.filter { it.start < it.end },
            TextRange(place(selection.start), place(selection.end)),
        )
    }

    /** The user changed the text to [now]. What they wrote gets the styles in [next], or loses them. */
    fun typed(now: String, cursor: TextRange, next: Map<Style, Boolean> = emptyMap()): Formatted {
        // With "aa", only the cursor tells which one is new.
        val after = text.commonSuffixWith(now).length.coerceAtMost(now.length - cursor.max)
        val from = text.commonPrefixWith(now).length.coerceAtMost(minOf(text.length, now.length) - after)
        val to = text.length - after
        val with = now.substring(from, now.length - after)
        val gone = text.substring(from, to)
        val written = replace(from, to, with).copy(selection = cursor)
        val styled = next.entries.fold(written) { it, (style, on) -> it.style(TextRange(from, from + with.length), style, on) }
        val line = lineAt(from)
        return when {
            with == "\n" && gone.isEmpty() && line.marker > 0 && from >= line.start + line.marker -> styled.continueList(line)
            // Going back over the space of "• " removes all of it.
            with.isEmpty() && gone.length == 1 && line.marker > 0 && to == line.start + line.marker -> styled.replace(line.start, from, "")
            '\n' in gone || '\n' in with -> styled.renumber(from)
            else -> styled
        }
    }

    private fun continueList(line: Line) = when {
        line.number == null -> if (line.isEmpty) endList(line) else replace(selection.start, selection.end, BULLET)
        // Not every line that begins with a number is one of a list, such as "28. Dezember".
        !countsFromOne(line) -> this
        line.isEmpty -> endList(line)
        else -> replace(selection.start, selection.end, "${line.number + 1}. ").renumber(line.start)
    }

    /** Takes the line break away again, and the empty point too. */
    private fun endList(line: Line) = replace(line.start, line.start + line.marker + 1, "")

    /** Whether all that is selected has this style, or what is written next would get it. */
    fun has(style: Style): Boolean {
        val same = styles.filter { it.style == style }.sortedBy { it.start }
        if (selection.collapsed) return same.any { it.start.toInt() < selection.start && selection.start <= it.end.toInt() }
        var at = selection.min
        for (s in same) if (s.start.toInt() <= at) at = maxOf(at, s.end.toInt())
        return at >= selection.max
    }

    fun style(part: TextRange, style: Style, on: Boolean): Formatted {
        if (part.collapsed) return this
        val (same, others) = styles.partition { it.style == style || style is Style.Link && it.style is Style.Link }
        val rest = same.flatMap { listOf(span(it.start.toInt(), minOf(it.end.toInt(), part.min), it.style), span(maxOf(it.start.toInt(), part.max), it.end.toInt(), it.style)) }
            .filter { it.start < it.end }.toMutableList()
        if (on) {
            // Joined with what it touches.
            val touching = rest.filter { it.style == style && (it.end.toInt() == part.min || it.start.toInt() == part.max) }
            rest -= touching
            rest += span(minOf(part.min, touching.minOfOrNull { it.start.toInt() } ?: part.min), maxOf(part.max, touching.maxOfOrNull { it.end.toInt() } ?: part.max), style)
        }
        return copy(styles = (others + rest).sortedBy { it.start })
    }

    /** The link that the cursor or the selection is in. */
    val link: Span? get() = styles.firstOrNull { it.style is Style.Link && it.start.toInt() <= selection.min && selection.max <= it.end.toInt() }

    /** Makes a link of the selection, or changes the one that is there. Without either, [words] are put in. Null removes it. */
    fun linkTo(address: String?, words: String = ""): Formatted {
        val there = link?.let { TextRange(it.start.toInt(), it.end.toInt()) } ?: selection
        val style = Style.Link(address ?: return style(there, Style.Link(""), false))
        if (!there.collapsed) return style(there, style, true)
        val at = there.start
        return replace(at, at, words).style(TextRange(at, at + words.length), style, true)
    }

    /** Whether all lines of the selection belong to such a list. */
    fun inList(numbered: Boolean) = selectedLines().all { it.marker > 0 && (it.number != null) == numbered && (!numbered || countsFromOne(it)) }

    /** Makes a list of the selected lines, or no list if they are one. */
    fun toggleList(numbered: Boolean): Formatted {
        val on = !inList(numbered)
        val lines = selectedLines()
        // Empty lines between paragraphs are no points.
        val chosen = lines.filter { !it.isEmpty || it.marker > 0 }.ifEmpty { lines.take(1) }
        val before = lines.first().let { if (it.start == 0) null else lineAt(it.start - 1) }?.takeIf { it.number != null && countsFromOne(it) }
        var number = (before?.number ?: 0) + chosen.size
        // From the end, so that the places of the others stay right.
        val changed = chosen.asReversed().fold(this) { it, line ->
            val marker = if (!on) "" else if (numbered) "${number--}. " else BULLET
            it.replace(line.start, line.start + line.marker, marker)
        }
        return if (on && numbered) changed.renumber(lines.first().start) else changed
    }

    private class Line(val start: Int, val end: Int, val marker: Int, val number: Int?) {
        val isEmpty get() = end == start + marker
    }

    private fun lineAt(at: Int): Line {
        val start = text.lastIndexOf('\n', at - 1) + 1
        val end = text.indexOf('\n', at).let { if (it < 0) text.length else it }
        if (text.startsWith(BULLET, start)) return Line(start, end, BULLET.length, null)
        val number = NUMBER.matchAt(text, start) ?: return Line(start, end, 0, null)
        return Line(start, end, number.value.length, number.groupValues[1].toInt())
    }

    private fun selectedLines(): List<Line> = buildList {
        var line = lineAt(selection.min)
        add(line)
        while (line.end < selection.max) {
            line = lineAt(line.end + 1)
            add(line)
        }
    }

    private fun firstOf(line: Line): Line {
        var first = line
        while (first.start > 0) first = lineAt(first.start - 1).takeIf { it.number != null } ?: break
        return first
    }

    private fun countsFromOne(line: Line) = line.number != null && firstOf(line).number == 1

    /** Makes the numbers of the list at this place follow each other. */
    private fun renumber(at: Int): Formatted {
        var line = lineAt(at)
        if (!countsFromOne(line)) return this
        line = firstOf(line)
        var result = this
        var number = 1
        while (line.number != null) {
            val marker = "$number. "
            if (line.number != number) result = result.replace(line.start, line.start + line.marker, marker)
            val end = result.lineAt(line.start).end
            if (end == result.text.length) break
            line = result.lineAt(end + 1)
            number++
        }
        return result
    }

    companion object {
        const val BULLET = "• "
        private val NUMBER = Regex("""([0-9]{1,4})\. """)

        private fun span(start: Int, end: Int, style: Style) = Span(start.coerceAtLeast(0).toUInt(), end.coerceAtLeast(0).toUInt(), style)
    }
}

/** The address of a link as it was typed, made complete. Null if it is none. */
fun linkAddress(typed: String): String? {
    val address = typed.trim()
    val whole = when {
        "://" in address || address.startsWith("mailto:", ignoreCase = true) -> address
        '@' in address && '/' !in address -> "mailto:$address"
        else -> "https://$address"
    }
    return whole.takeIf { Regex("(https?://|mailto:)[^\\s/]\\S*", RegexOption.IGNORE_CASE).matches(it) }
}
