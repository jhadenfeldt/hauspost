package dev.hadenfeldt.hauspost.ui

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable

/** How far each list is scrolled, so that it is still there after reading a mail. */
class Places {
    /** By screen: what its list was made for, and the state of each of its pages. */
    private val screens = mutableMapOf<String, Pair<String, MutableMap<String, LazyListState>>>()

    /** The state for a list. A list of something else, such as other search words, starts at the top. */
    fun at(screen: String, of: String = "", page: String = ""): LazyListState {
        val known = screens[screen]?.takeIf { it.first == of } ?: (of to mutableMapOf<String, LazyListState>()).also { screens[screen] = it }
        return known.second.getOrPut(page) { LazyListState() }
    }

    fun forget(screen: String) {
        screens -= screen
    }

    companion object {
        val Saver = listSaver<Places, Any>(
            save = { places ->
                places.screens.flatMap { (screen, known) ->
                    known.second.flatMap { (page, list) -> listOf(screen, known.first, page, list.firstVisibleItemIndex, list.firstVisibleItemScrollOffset) }
                }
            },
            restore = { saved ->
                Places().apply {
                    saved.chunked(5).forEach { (screen, of, page, index, offset) ->
                        screens.getOrPut(screen as String) { of as String to mutableMapOf() }.second[page as String] = LazyListState(index as Int, offset as Int)
                    }
                }
            },
        )
    }
}

@Composable
fun rememberPlaces() = rememberSaveable(saver = Places.Saver) { Places() }
