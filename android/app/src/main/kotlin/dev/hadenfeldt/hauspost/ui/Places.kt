package dev.hadenfeldt.hauspost.ui

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable

/** How far each list is scrolled, so that it is still there after reading a mail. */
class Places {
    /** By screen: what its list was made for, and its state. */
    private val screens = mutableMapOf<String, Pair<String, LazyListState>>()

    /** The state for a list. A list of something else, such as other search words or the other half of the inbox, starts at the top. */
    fun at(screen: String, of: String = ""): LazyListState =
        (screens[screen]?.takeIf { it.first == of } ?: (of to LazyListState()).also { screens[screen] = it }).second

    fun forget(screen: String) {
        screens -= screen
    }

    companion object {
        val Saver = listSaver<Places, Any>(
            save = { places ->
                places.screens.flatMap { (screen, known) -> known.let { (of, list) -> listOf(screen, of, list.firstVisibleItemIndex, list.firstVisibleItemScrollOffset) } }
            },
            restore = { saved ->
                Places().apply {
                    saved.chunked(4).forEach { (screen, of, index, offset) ->
                        screens[screen as String] = of as String to LazyListState(index as Int, offset as Int)
                    }
                }
            },
        )
    }
}

@Composable
fun rememberPlaces() = rememberSaveable(saver = Places.Saver) { Places() }
