package dev.hadenfeldt.hauspost.ui

import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.hadenfeldt.hauspost.R
import dev.hadenfeldt.hauspost.Search
import dev.hadenfeldt.hauspost.UiState
import uniffi.hauspost.InboxRow

@Composable
fun SearchScreen(
    state: UiState, search: Search,
    /** What is in the field, which can be ahead of [search]. */
    text: String,
    onSearch: (text: String, attached: Boolean) -> Unit, onAccount: (Long?) -> Unit, onBack: () -> Unit,
    onOpen: (InboxRow) -> Unit, onPeek: (InboxRow, Boolean) -> Unit,
    /** Asks the servers again that did not answer. */
    onAgain: () -> Unit = {}, list: LazyListState = rememberLazyListState(),
) {
    val palette = LocalPalette.current
    val accounts = state.accounts.associateBy { it.id }
    val field = remember { FocusRequester() }
    val focus = LocalFocusManager.current
    LaunchedEffect(Unit) { if (text.isEmpty() && !search.attached) field.requestFocus() } // not when coming back from a result
    Column(Modifier.fillMaxSize().systemBarsPadding().imePadding()) {
        Row(Modifier.padding(start = 6.dp, top = 8.dp, end = 16.dp, bottom = 4.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
            IconButton(Icons.Back, stringResource(R.string.search_close), onBack)
            Row(
                Modifier.weight(1f).clip(RoundedCornerShape(8.dp)).background(palette.button).heightIn(min = 48.dp).padding(start = 12.dp),
                Arrangement.spacedBy(10.dp), Alignment.CenterVertically,
            ) {
                Glyph(Icons.Search, null, Modifier.size(18.dp), palette.faint)
                val label = stringResource(R.string.search_mail)
                Box(Modifier.weight(1f)) {
                    if (text.isEmpty()) Text(label, color = palette.faint, maxLines = 1)
                    BasicTextField(
                        text, { onSearch(it, search.attached) }, Modifier.fillMaxWidth().focusRequester(field).semantics { contentDescription = label },
                        textStyle = LocalTextStyle.current.copy(color = palette.ink), singleLine = true, cursorBrush = SolidColor(palette.accent),
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search), keyboardActions = KeyboardActions { focus.clearFocus(); onAgain() },
                    )
                }
                if (text.isNotEmpty()) IconButton(Icons.Close, stringResource(R.string.search_clear)) { onSearch("", search.attached); field.requestFocus() }
            }
        }
        if (accounts.size > 1) {
            val counts = search.rows.groupingBy { it.row.account }.eachCount() + (null to search.rows.size)
            Tabs(state.copy(tabs = setOfNotNull(search.account), counts = counts), onAccount, onToggle = null)
        }
        Box(
            Modifier.padding(start = 16.dp, top = 2.dp, bottom = 4.dp).clip(RoundedCornerShape(8.dp)).background(if (search.attached) palette.selected else palette.button)
                .toggleable(search.attached, role = Role.Checkbox) { onSearch(text, it) }.heightIn(min = 44.dp).padding(horizontal = 14.dp),
            Alignment.Center,
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Glyph(if (search.attached) Icons.Check else Icons.Clip, null, Modifier.size(16.dp))
                Text(stringResource(R.string.with_attachment), fontWeight = FontWeight.Medium)
            }
        }
        val shown = search.shown
        if (search.asked) {
            val found = pluralStringResource(if (search.more) R.plurals.search_found_newest else R.plurals.search_found, shown.size, shown.size)
            Box(Modifier.semantics { liveRegion = LiveRegionMode.Polite }) { Section(
                when {
                    search.busy && shown.isEmpty() -> stringResource(R.string.searching)
                    search.busy -> "$found · ${stringResource(R.string.searching)}"
                    shown.isEmpty() -> stringResource(R.string.search_nothing)
                    else -> found
                },
            ) }
            val failed = state.accounts.filter { it.id in search.failed && (search.account == null || it.id == search.account) }
            if (failed.isNotEmpty()) Row(Modifier.padding(start = 16.dp, end = 4.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.search_failed, failed.joinToString { it.name }), Modifier.weight(1f), palette.faint, fontSize = 13.sp)
                if (!search.busy) SmallButton(R.string.try_again, onAgain)
            }
        } else {
            Text(stringResource(R.string.search_hint), Modifier.padding(16.dp), palette.faint)
        }
        if (search.asked) LazyColumn(Modifier.weight(1f), list, contentPadding = PaddingValues(bottom = 24.dp)) {
            items(shown, key = { "${it.row.account} ${it.row.thread}" }) { found ->
                val account = accounts[found.row.account] ?: return@items
                NewRow(found.row, account, showAccount = search.account == null && accounts.size > 1, { onPeek(found.row, found.seen) }, found.seen) { onOpen(found.row) }
            }
        }
    }
}
