package dev.hadenfeldt.hauspost

import android.content.Context
import androidx.core.content.edit

/** What a swipe on a conversation in the inbox does. */
enum class Swipe {
    Archive,
    Delete,
    /** Marks it as read, or as unread when it is read already. */
    Read,
    /** Asks until when. */
    Snooze,
    Spam,
    None,
}

data class Swipes(val right: Swipe = Swipe.Archive, val left: Swipe = Swipe.Read) {
    fun save(context: Context) = settings(context).edit {
        putString("swipe_right", right.name)
        putString("swipe_left", left.name)
    }

    companion object {
        private fun settings(context: Context) = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

        fun of(context: Context): Swipes {
            fun saved(key: String) = settings(context).getString(key, null).let { name -> Swipe.entries.find { it.name == name } }
            val usual = Swipes()
            return Swipes(saved("swipe_right") ?: usual.right, saved("swipe_left") ?: usual.left)
        }
    }
}
