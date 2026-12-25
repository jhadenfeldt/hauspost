package io.github.jhadenfeldt.hauspost.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DrawerValue
import androidx.compose.material3.ModalNavigationDrawer
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDrawerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.jhadenfeldt.hauspost.MailViewModel
import io.github.jhadenfeldt.hauspost.R
import io.github.jhadenfeldt.hauspost.Toast
import io.github.jhadenfeldt.hauspost.UiState
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.hauspost.Account

@Composable
fun HauspostApp(model: MailViewModel) {
    val state by model.state.collectAsStateWithLifecycle()
    HauspostTheme {
        Box(Modifier.fillMaxSize().background(LocalPalette.current.background)) {
            val adding = state.adding
            val open = state.open
            when {
                !state.ready -> Unit
                adding != null || state.accounts.isEmpty() -> {
                    LaunchedEffect(adding == null) { if (adding == null) model.startAdding() }
                    if (adding != null) {
                        val leave = state.accounts.isNotEmpty()
                        BackHandler(enabled = leave || adding.step == 2, onBack = model::stepBack)
                        AddAccountScreen(adding, canClose = leave, model::edit, model::nextStep, model::stepBack, model::stopAdding)
                    }
                }
                open != null -> {
                    BackHandler(onBack = model::closeConversation)
                    ConversationScreen(
                        open, state.accounts.first { it.id == open.account }, model::closeConversation,
                        onArchive = { model.archive(open.account, open.thread) },
                        onDelete = { model.delete(open.account, open.thread) },
                    )
                }
                else -> Home(state, model)
            }
            state.toast?.let { ToastBar(it, onUndo = { model.undo(it) }, onGone = { model.dismiss(it) }, Modifier.align(Alignment.BottomCenter)) }
        }
    }
}

@Composable
private fun Home(state: UiState, model: MailViewModel) {
    val drawer = rememberDrawerState(DrawerValue.Closed)
    val scope = rememberCoroutineScope()
    BackHandler(drawer.isOpen) { scope.launch { drawer.close() } }
    ModalNavigationDrawer(
        drawerState = drawer,
        gesturesEnabled = drawer.isOpen, // swipes on the list archive and mark as read
        scrimColor = Color.Black.copy(alpha = .5f),
        drawerContent = {
            Drawer(
                state.accounts, state.counts[null] ?: 0,
                onInbox = { scope.launch { drawer.close() } },
                onAdd = { scope.launch { drawer.close() }; model.startAdding() },
                onRemove = model::removeAccount,
            )
        },
    ) {
        InboxScreen(
            state,
            onMenu = { scope.launch { drawer.open() } },
            onTab = model::showTab, onRefresh = model::refresh, onMore = model::loadMoreSeen,
            onOpen = model::open, onArchive = { model.archive(it.account, it.thread) },
            onSeen = model::markSeen, onAllSeen = model::markAllSeen,
        )
    }
}

@Composable
fun Drawer(accounts: List<Account>, newCount: Int, onInbox: () -> Unit, onAdd: () -> Unit, onRemove: (Long) -> Unit) {
    val palette = LocalPalette.current
    var removing by remember { mutableStateOf<Account?>(null) }
    Column(
        Modifier.width(304.dp).fillMaxHeight().background(palette.drawer).systemBarsPadding().padding(10.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
            DrawerRow(Modifier.background(palette.selected).clickable(onClick = onInbox)) {
                Glyph(Icons.Inbox, null)
                Text(stringResource(R.string.inbox), Modifier.weight(1f), fontWeight = Strong)
                if (newCount > 0) Text("$newCount", color = palette.faint)
            }
            Text(
                stringResource(R.string.accounts), Modifier.padding(start = 10.dp, top = 18.dp, bottom = 6.dp),
                color = palette.faint, fontSize = 12.sp, fontWeight = FontWeight.SemiBold,
            )
            accounts.forEach { account ->
                DrawerRow {
                    AccountBar(palette.account(account.color.toInt()), Modifier.height(24.dp))
                    Text(account.name, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    TextButton(onClick = { removing = account }) { Text(stringResource(R.string.remove), color = palette.faint, fontSize = 13.sp) }
                }
            }
        }
        DrawerRow(Modifier.clickable(onClick = onAdd)) {
            Glyph(Icons.Plus, null)
            Text(stringResource(R.string.add_account))
        }
    }
    removing?.let { account ->
        AlertDialog(
            onDismissRequest = { removing = null },
            title = { Text(stringResource(R.string.remove_title, account.name)) },
            text = { Text(stringResource(R.string.remove_text)) },
            confirmButton = { TextButton({ removing = null; onRemove(account.id) }) { Text(stringResource(R.string.remove)) } },
            dismissButton = { TextButton({ removing = null }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}

@Composable
private fun DrawerRow(modifier: Modifier = Modifier, content: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit) =
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).then(modifier).heightIn(min = 48.dp).padding(horizontal = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically, content = content,
    )

/** The colored mark that says which account something belongs to. */
@Composable
fun AccountBar(color: Color, modifier: Modifier = Modifier) =
    Spacer(modifier.width(5.dp).clip(RoundedCornerShape(3.dp)).background(color))

@Composable
fun ToastBar(toast: Toast, onUndo: () -> Unit, onGone: () -> Unit, modifier: Modifier = Modifier) {
    val palette = LocalPalette.current
    LaunchedEffect(toast) {
        delay(6_000)
        onGone()
    }
    Row(
        modifier.navigationBarsPadding().padding(16.dp).widthIn(max = 480.dp).fillMaxWidth().clip(RoundedCornerShape(10.dp))
            .background(palette.ink).padding(start = 16.dp, end = 6.dp).semantics { liveRegion = LiveRegionMode.Polite },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(stringResource(if (toast.archived) R.string.archived else R.string.deleted), Modifier.weight(1f), color = palette.background)
        TextButton(onUndo) { Text(stringResource(R.string.undo), color = palette.background, fontWeight = FontWeight.Bold) }
    }
}

@Composable
fun IconButton(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, onClick: () -> Unit) =
    Box(Modifier.size(48.dp).clip(RoundedCornerShape(8.dp)).clickable(onClick = onClick), Alignment.Center) { Glyph(icon, label) }
