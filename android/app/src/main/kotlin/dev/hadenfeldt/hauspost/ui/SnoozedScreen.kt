package dev.hadenfeldt.hauspost.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.hadenfeldt.hauspost.R
import dev.hadenfeldt.hauspost.UiState
import uniffi.hauspost.InboxRow

/** Mail that is not in the inbox for now, with the time it comes back. */
@Composable
fun SnoozedScreen(
    state: UiState, onBack: () -> Unit, onOpen: (InboxRow) -> Unit, onPeek: (InboxRow, Boolean) -> Unit,
    onTab: (Long?) -> Unit = {}, onToggle: (Long) -> Unit = {},
) {
    val accounts = state.accounts.associateBy { it.id }
    Column(Modifier.fillMaxSize().systemBarsPadding()) {
        Row(Modifier.padding(top = 8.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            FirstButton(Icons.Back, stringResource(R.string.back), onClick = onBack)
            Text(stringResource(R.string.snoozed), Modifier.semantics { heading() }, fontSize = 22.sp, lineHeight = 28.sp, letterSpacing = (-.4).sp, fontWeight = Strong)
        }
        ListTabs(state, state.snoozed.map { it.row.account }, onTab, onToggle)
        val snoozed = state.snoozed.filter { state.lists(it.row.account) }
        Text(stringResource(if (snoozed.isEmpty()) R.string.nothing_snoozed else R.string.snoozed_text), Modifier.padding(horizontal = Edge, vertical = 8.dp), LocalPalette.current.faint, fontSize = 13.sp)
        LazyColumn(contentPadding = PaddingValues(bottom = 72.dp)) { // room for the message about what was done
            items(snoozed, key = { "${it.row.account} ${it.row.thread}" }) { (row, seen, until) ->
                val account = accounts[row.account] ?: return@items
                NewRow(row, account, showAccount = accounts.size > 1 && state.listTabs.size != 1, { onPeek(row, seen) }, seen, due = dueTime(LocalContext.current, until)) { onOpen(row) }
            }
        }
    }
}
