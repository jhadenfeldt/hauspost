package dev.hadenfeldt.hauspost

/**
 * The colors to tell accounts apart. Accounts are stored with a position in this list, so new ones
 * go at the end. The shades are in the theme, and the one for notifications is here.
 */
enum class AccountColor(val label: Int, val notification: Long) {
    Blue(R.string.color_blue, 0xFF1F5FBF),
    Orange(R.string.color_orange, 0xFFB4500B),
    Teal(R.string.color_teal, 0xFF0C7566),
    Pink(R.string.color_pink, 0xFFA83268),
    Green(R.string.color_green, 0xFF256F2A),
    Purple(R.string.color_purple, 0xFF7B3FC4),
    Red(R.string.color_red, 0xFFC5221F),
    Yellow(R.string.color_yellow, 0xFF7D5B00),
    Cyan(R.string.color_cyan, 0xFF096C83),
    Lime(R.string.color_lime, 0xFF526800),
    Brown(R.string.color_brown, 0xFF7A5540),
    Gray(R.string.color_gray, 0xFF5A6270),
    ;

    companion object {
        /** The first one that no account has yet. */
        fun free(used: Collection<Int>): Int = (entries.firstOrNull { it.ordinal !in used } ?: entries[used.size % entries.size]).ordinal
    }
}
