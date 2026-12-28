package dev.hadenfeldt.hauspost

import androidx.compose.ui.text.TextRange
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.hauspost.Span
import uniffi.hauspost.Style

class FormattingTest {
    /** "|" is the cursor, and two of them the selection. */
    private fun text(marked: String, vararg styles: Span): Formatted {
        val at = marked.indexOf('|')
        val to = marked.lastIndexOf('|')
        return Formatted(marked.replace("|", ""), styles.toList(), TextRange(at, if (to > at) to - 1 else at))
    }

    private fun Formatted.marked() = StringBuilder(text).insert(selection.max, "|").apply { if (!selection.collapsed) insert(selection.min, "|") }.toString()

    private fun span(start: Int, end: Int, style: Style = Style.Bold) = Span(start.toUInt(), end.toUInt(), style)

    /** As the keyboard does it. */
    private fun Formatted.type(what: String, next: Map<Style, Boolean> = emptyMap()) =
        typed(text.replaceRange(selection.min, selection.max, what), TextRange(selection.min + what.length), next)

    private fun Formatted.back() = typed(text.removeRange(selection.start - 1, selection.start), TextRange(selection.start - 1))

    @Test fun stylesFollowTheText() {
        val bold = arrayOf(span(3, 6))
        assertEquals(listOf(span(3, 8)), text("ab cde| f", *bold).type("xy").styles) // goes on
        assertEquals(listOf(span(5, 8)), text("ab |cde f", *bold).type("xy").styles)
        assertEquals(listOf(span(3, 7)), text("ab c|de f", *bold).type("x").styles)
        assertEquals(listOf(span(2, 5)), text("a|b cde f", *bold).back().styles)
        assertEquals(listOf(span(3, 5)), text("ab cde| f", *bold).back().styles)
        assertEquals(emptyList<Span>(), text("a|b cde f|", *bold).type("").styles)
        assertEquals(listOf(span(3, 4)), text("ab c|de |f", *bold).type("").styles)
        assertEquals(listOf(span(3, 5)), text("ab |cde| f", *bold).type("cx").styles) // corrected by the keyboard
        assertEquals(listOf(span(3, 6, Style.Link("https://x.example"))), text("ab cde|", span(3, 6, Style.Link("https://x.example"))).type(" x").styles)
        // Only the cursor tells which "a" is new.
        assertEquals(listOf(span(1, 2)), text("|a", span(0, 1)).type("a").styles)
        assertEquals(listOf(span(0, 2)), text("a|", span(0, 1)).type("a").styles)
    }

    @Test fun stylesAreTurnedOnAndOff() {
        val some = text("|ab| cd", span(2, 4))
        assertFalse(some.has(Style.Bold))
        val on = some.style(some.selection, Style.Bold, true)
        assertEquals(listOf(span(0, 4)), on.styles)
        assertTrue(on.has(Style.Bold))
        assertEquals(listOf(span(2, 4)), on.style(on.selection, Style.Bold, false).styles)
        assertEquals(listOf(span(0, 1), span(3, 4)), on.style(TextRange(1, 3), Style.Bold, false).styles)
        assertEquals(listOf(span(0, 4), span(1, 2, Style.Italic)), on.style(TextRange(1, 2), Style.Italic, true).styles)
        // With the cursor alone, for what comes next.
        val next = text("ab |").type("c", mapOf(Style.Bold to true, Style.Italic to true)).type("d")
        assertEquals(setOf(span(3, 5), span(3, 5, Style.Italic)), next.styles.toSet())
        assertEquals(listOf(span(3, 5)), text("ab cd|", span(3, 5)).type("e", mapOf(Style.Bold to false)).type("f").styles)
    }

    @Test fun listsGoOn() {
        assertEquals("• a\n• |", text("• a|").type("\n").marked())
        assertEquals("• a\n• |b", text("• a|b").type("\n").marked())
        assertEquals("• a\n|", text("• a\n• |").type("\n").marked())
        assertEquals("• a\n|", text("• a\n• |").back().marked())
        assertEquals("1. a\n2. |\n3. b\n4. c\nd", text("1. a|\n2. b\n3. c\nd").type("\n").marked())
        assertEquals("1. a|\n2. c", text("1. a\n2. |b\n3. c").run { typed("1. a\n3. c", TextRange(4)) }.marked())
        assertEquals("28. Dezember\n|", text("28. Dezember|").type("\n").marked())
        assertEquals("a\n|", text("a|").type("\n").marked())
        assertEquals("\n|• a", text("|• a").type("\n").marked())
    }

    @Test fun listsAreMadeAndUndone() {
        assertEquals("• |", text("|").toggleList(false).marked())
        assertEquals("a\n• b|\nc", text("a\nb|\nc").toggleList(false).marked())
        val lines = text("|a\n\nb|\nc", span(3, 4)).toggleList(true)
        assertEquals("1. |a\n\n2. b|\nc", lines.marked())
        assertEquals(listOf(span(9, 10)), lines.styles)
        assertEquals("1. |a\n2. b|\nc", text("|a\nb|\nc").toggleList(true).marked())
        val bullets = text("1. |a\n2. b|\nc").toggleList(false)
        assertEquals("• |a\n• b|\nc", bullets.marked())
        assertTrue(bullets.inList(false) && !bullets.inList(true))
        assertEquals("|a\nb|\nc", bullets.toggleList(false).marked())
        // Goes on with the list above.
        assertEquals("1. a\n2. b|\n3. c", text("1. a\nb|\n2. c").toggleList(true).marked())
    }

    @Test fun linksAreSetAndRemoved() {
        val link = Style.Link("https://x.example")
        val set = text("see |this| now").linkTo(link.to)
        assertEquals(listOf(span(4, 8, link)), set.styles)
        val inside = set.copy(selection = TextRange(5))
        assertEquals(link, inside.link?.style)
        assertEquals(listOf(span(4, 8, Style.Link("mailto:a@b.org"))), inside.linkTo("mailto:a@b.org").styles)
        assertEquals(emptyList<Span>(), inside.linkTo(null).styles)
        val put = text("see |").linkTo(link.to, "here")
        assertEquals("see here|" to listOf(span(4, 8, link)), put.marked() to put.styles)
        assertEquals(
            listOf("https://x.example/a", "mailto:a@b.org", "HTTP://x.example", null, null, null, null),
            listOf(" x.example/a ", "a@b.org", "HTTP://x.example", "", "a b", "ftp://x", "https://").map(::linkAddress),
        )
    }
}
