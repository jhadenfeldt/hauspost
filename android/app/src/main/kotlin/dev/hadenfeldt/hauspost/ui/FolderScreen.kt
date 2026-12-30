package dev.hadenfeldt.hauspost.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.remember
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.hadenfeldt.hauspost.OpenConversation
import dev.hadenfeldt.hauspost.OpenFolder
import dev.hadenfeldt.hauspost.R
import dev.hadenfeldt.hauspost.UiState
import uniffi.hauspost.Folder
import uniffi.hauspost.InboxRow
import uniffi.hauspost.OwnFolder

val OwnFolder.folder get() = Folder.Own(account, mailbox)

val Folder.icon
    get() = when (this) {
        Folder.Inbox -> Icons.Inbox
        Folder.Sent -> Icons.Sent
        Folder.Archive -> Icons.Archive
        Folder.Trash -> Icons.Delete
        Folder.Spam -> Icons.Spam
        is Folder.Own -> Icons.Folder
    }

@Composable
fun Folder.title(own: List<OwnFolder>) = when (this) {
    Folder.Inbox -> stringResource(R.string.inbox)
    Folder.Sent -> stringResource(R.string.sent)
    Folder.Archive -> stringResource(R.string.archive)
    Folder.Trash -> stringResource(R.string.trash)
    Folder.Spam -> stringResource(R.string.spam)
    is Folder.Own -> own.find { it.folder == this }?.name.orEmpty()
}

/** Further to the right when it is in another one, but never so far that no name fits. */
@Composable
fun RowScope.FolderName(folder: OwnFolder) {
    Glyph(Icons.Folder, null, Modifier.padding(start = 20.dp * folder.depth.toInt().coerceAtMost(4)))
    Text(folder.name, Modifier.weight(1f), maxLines = 2, overflow = TextOverflow.Ellipsis)
}

@Composable
fun FolderScreen(
    state: UiState, open: OpenFolder, onBack: () -> Unit, onOpen: (InboxRow) -> Unit,
    /** Loads older mail, or asks again. */
    onMore: () -> Unit, list: LazyListState = rememberLazyListState(),
    onTab: (Long?) -> Unit = {}, onToggle: (Long) -> Unit = {},
) {
    val accounts = state.accounts.associateBy { it.id }
    val isSpam = open.folder == Folder.Spam
    Column(Modifier.fillMaxSize().systemBarsPadding()) {
        Row(Modifier.padding(top = 8.dp, end = Edge, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            FirstButton(Icons.Back, stringResource(R.string.back), onClick = onBack)
            Text(
                open.folder.title(state.folders), Modifier.weight(1f, fill = false).semantics { heading() }, fontSize = 22.sp, lineHeight = 28.sp, letterSpacing = (-.4).sp, fontWeight = Strong,
                maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
        if (open.folder !is Folder.Own) ListTabs(state, null, onTab, onToggle)
        Problems(state)
        val rows = open.rows.filter { open.folder is Folder.Own || state.lists(it.row.account) } // at once, before they are read again
        val scroll = rememberFastScroll(list)
        val dateMarks = rememberDateMarks()
        val marks = if (!scroll.visible) emptyList() else remember(rows) { dateMarks(rows.map { it.row.receivedAt }, 0) }
        FastScroll(scroll, marks, end = rows.size, loaded = rows.size) { LazyColumn(state = list, contentPadding = PaddingValues(bottom = 72.dp)) { // room for the message about what was done
            items(rows, key = { "${it.row.account} ${it.row.thread}" }) { (row, seen) ->
                val account = accounts[row.account] ?: return@items
                // Every row in Spam is that, so there is no need to say it on each.
                if (isSpam) SeenRow(row.copy(possibleSpam = false), account, suspicious = true) { onOpen(row) }
                else NewRow(row, account, showAccount = open.folder !is Folder.Own && accounts.size > 1 && state.listTabs.size != 1, seen = seen, sent = open.folder == Folder.Sent) { onOpen(row) }
            }
            item("end") {
                val faint = LocalPalette.current.faint
                when {
                    open.loading -> Text(stringResource(R.string.loading_message), Modifier.padding(Edge), faint)
                    open.failed -> Row(Modifier.padding(start = Edge, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text(stringResource(R.string.folder_failed), Modifier.weight(1f), faint)
                        SmallButton(R.string.try_again, onMore)
                    }
                    open.more -> LaunchedEffect(open) { onMore() }
                    rows.isEmpty() -> Text(stringResource(if (isSpam) R.string.no_spam else R.string.folder_empty), Modifier.padding(Edge), faint)
                }
            }
        } }
    }
}

/** Where a conversation can go from here, besides what has a button of its own. */
fun OpenConversation.targets(folders: List<OwnFolder>): List<Pair<Folder, OwnFolder?>> = buildList {
    if (!inInbox || from != null) add(Folder.Inbox to null)
    if ((!inInbox || from != null) && from != Folder.Archive) add(Folder.Archive to null)
    folders.filter { it.account == account && it.folder != from }.forEach { add(it.folder to it) }
}

@Composable
fun MoveDialog(targets: List<Pair<Folder, OwnFolder?>>, onClose: () -> Unit, onMove: (Folder, String) -> Unit) = AlertDialog(
    onDismissRequest = onClose,
    title = { Text(stringResource(R.string.move_to)) },
    text = {
        Column(Modifier.verticalScroll(rememberScrollState())) {
            targets.forEach { (folder, own) ->
                val name = own?.name ?: folder.title(emptyList())
                Row(
                    Modifier.fillMaxWidth().clickable(role = Role.Button) { onMove(folder, name) }.heightIn(min = 48.dp),
                    Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
                ) {
                    if (own != null) FolderName(own) else {
                        Glyph(folder.icon, null)
                        Text(name)
                    }
                }
            }
        }
    },
    confirmButton = { TextButton(onClose) { Text(stringResource(R.string.cancel)) } },
)
