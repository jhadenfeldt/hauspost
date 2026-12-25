package dev.hadenfeldt.hauspost

import android.graphics.Color
import kotlin.math.abs

/**
 * The colors to tell accounts apart. Accounts are stored with a position in this list, so new ones
 * go at the end. The shades are in the theme, and the one for notifications is here.
 */
enum class AccountColor(val label: Int, val notification: Long, private val hue: Float? = null) {
    Blue(R.string.color_blue, 0xFF1F5FBF, 215f),
    Orange(R.string.color_orange, 0xFFB4500B, 28f),
    Teal(R.string.color_teal, 0xFF0C7566, 172f),
    Pink(R.string.color_pink, 0xFFA83268, 333f),
    Green(R.string.color_green, 0xFF256F2A, 130f),
    Purple(R.string.color_purple, 0xFF7B3FC4, 265f),
    Red(R.string.color_red, 0xFFC5221F, 3f),
    Yellow(R.string.color_yellow, 0xFF7D5B00, 47f),
    Cyan(R.string.color_cyan, 0xFF096C83, 190f),
    Lime(R.string.color_lime, 0xFF526800, 75f),
    Brown(R.string.color_brown, 0xFF7A5540),
    Gray(R.string.color_gray, 0xFF5A6270),
    ;

    companion object {
        /** The one closest to [wanted], or the first free one when another account has that. */
        fun free(wanted: Int?, used: Collection<Int>): Int {
            val free = entries.filter { it.ordinal !in used }
            val next = free.firstOrNull() ?: entries[used.size % entries.size]
            val closest = wanted?.let(::closest) ?: return next.ordinal
            return (if (free.isEmpty() || closest in free) closest else next).ordinal
        }

        private fun closest(rgb: Int): AccountColor {
            val hsv = FloatArray(3)
            Color.colorToHSV(rgb, hsv)
            if (hsv[1] < 0.15f) return Gray
            return entries.filter { it.hue != null }.minBy { color -> abs(color.hue!! - hsv[0]).let { minOf(it, 360 - it) } }
        }
    }
}
