package dev.hadenfeldt.hauspost.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.hadenfeldt.hauspost.R
import dev.hadenfeldt.hauspost.UiState
import kotlinx.coroutines.launch
import uniffi.hauspost.Account
import uniffi.hauspost.InboxRow
import uniffi.hauspost.MailException
import kotlin.math.roundToInt

@Composable
fun InboxScreen(
    state: UiState,
    onMenu: () -> Unit,
    onTab: (Long?) -> Unit,
    onRefresh: () -> Unit,
    onMore: () -> Unit,
    onOpen: (InboxRow) -> Unit,
    onArchive: (InboxRow) -> Unit,
    onSeen: (InboxRow) -> Unit,
    onAllSeen: () -> Unit,
    onCompose: () -> Unit,
    onDrafts: () -> Unit,
) {
    val palette = LocalPalette.current
    val accounts = state.accounts.associateBy { it.id }
    Box(Modifier.fillMaxSize().background(palette.background)) {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            Row(Modifier.padding(start = 6.dp, top = 8.dp, end = 6.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(Icons.Menu, stringResource(R.string.menu), onMenu)
                Text(stringResource(R.string.inbox), Modifier.semantics { heading() }, fontSize = 20.sp, fontWeight = Strong)
            }
            if (state.accounts.size > 1) Tabs(state, onTab)
            Problem(state)
            if (state.drafts.any { it.error != null }) {
                Text(
                    stringResource(R.string.status_not_sent),
                    Modifier.fillMaxWidth().clickable(onClick = onDrafts).heightIn(min = 48.dp).padding(horizontal = 16.dp, vertical = 13.dp),
                    fontWeight = FontWeight.SemiBold,
                )
            }
            PullToRefreshBox(state.refreshing, onRefresh, Modifier.weight(1f)) {
                val bottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
                LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = bottom + 88.dp)) {
                    if (state.new.isEmpty()) {
                        item("nothing") {
                            Row(Modifier.heightIn(min = 52.dp).padding(horizontal = 16.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
                                Glyph(Icons.Check, null, tint = palette.faint)
                                Text(stringResource(if (state.seen.isEmpty()) R.string.empty_inbox else R.string.nothing_new), color = palette.faint)
                            }
                        }
                    } else {
                        item("new") {
                            Section(stringResource(R.string.section_new)) {
                                TextButton(onAllSeen) {
                                    Text(stringResource(R.string.mark_all_read), color = palette.accent, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                                }
                            }
                        }
                        items(state.new, key = { "n${it.account} ${it.thread}" }) { row ->
                            val account = accounts[row.account] ?: return@items
                            Swipeable(onArchive = { onArchive(row) }, onSeen = { onSeen(row) }, Modifier.animateItem()) {
                                NewRow(row, account, showAccount = state.tab == null && accounts.size > 1) { onOpen(row) }
                            }
                        }
                    }
                    if (state.seen.isNotEmpty()) {
                        item("seen") { Section(stringResource(R.string.section_seen)) }
                        items(state.seen, key = { "s${it.account} ${it.thread}" }) { row ->
                            val account = accounts[row.account] ?: return@items
                            Swipeable(onArchive = { onArchive(row) }, onSeen = null, Modifier.animateItem()) {
                                SeenRow(row, account) { onOpen(row) }
                            }
                        }
                        item("more") { LaunchedEffect(state.seen.size) { onMore() } }
                    }
                }
            }
        }
        if (state.senders.isNotEmpty()) {
            Box(
                Modifier.align(Alignment.BottomEnd).navigationBarsPadding().padding(end = 18.dp, bottom = if (state.toast == null) 22.dp else 88.dp).size(56.dp)
                    .clip(RoundedCornerShape(16.dp)).background(palette.accent).clickable(role = Role.Button, onClick = onCompose),
                Alignment.Center,
            ) { Glyph(Icons.Pen, stringResource(R.string.new_message), Modifier.size(24.dp), palette.onAccent) }
        }
    }
}

@Composable
private fun Tabs(state: UiState, onTab: (Long?) -> Unit) {
    val palette = LocalPalette.current
    val tabs = listOf(Triple(null, stringResource(R.string.tab_all), palette.ink)) +
        state.accounts.map { Triple(it.id, it.name, palette.account(it.color.toInt())) }
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(start = 12.dp, end = 12.dp, top = 2.dp, bottom = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        tabs.forEach { (id, name, color) ->
            val on = state.tab == id
            Row(
                Modifier.clip(RoundedCornerShape(8.dp)).background(if (on) palette.selected else palette.background)
                    .selectable(on, role = Role.Tab) { onTab(id) }.heightIn(min = 48.dp).padding(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(7.dp), verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(name, color = color, fontWeight = if (on) Strong else FontWeight.Medium, maxLines = 1)
                state.counts[id]?.takeIf { it > 0 }?.let { Text("$it", color = palette.faint, fontSize = 12.sp) }
            }
        }
    }
}

@Composable
private fun Problem(state: UiState) {
    val (id, problem) = state.problems.entries.firstOrNull { it.value !is MailException.Offline } ?: state.problems.entries.firstOrNull() ?: return
    val name = state.accounts.firstOrNull { it.id == id }?.name ?: return
    val text = when (problem) {
        is MailException.Offline -> stringResource(R.string.status_offline)
        is MailException.AuthFailed -> stringResource(R.string.status_auth, name)
        else -> stringResource(R.string.status_other, name, problem.message.orEmpty())
    }
    Text(text, Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp), color = LocalPalette.current.faint, fontSize = 13.sp)
}

@Composable
private fun Section(title: String, action: @Composable () -> Unit = {}) =
    Row(Modifier.fillMaxWidth().heightIn(min = 44.dp).padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(title, Modifier.weight(1f).semantics { heading() }, LocalPalette.current.faint, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
        action()
    }

@Composable
private fun NewRow(row: InboxRow, account: Account, showAccount: Boolean, onOpen: () -> Unit) {
    val palette = LocalPalette.current
    Row(
        Modifier.fillMaxWidth().background(palette.background).clickable(onClick = onOpen).height(IntrinsicSize.Min).padding(horizontal = 16.dp, vertical = 9.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        AccountBar(palette.account(account.color.toInt()), Modifier.fillMaxHeight())
        Column(Modifier.weight(1f)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Line(row.sender + if (row.messages > 1u) "  ${row.messages}" else "", Modifier.weight(1f), strong = true)
                if (row.hasAttachment) Glyph(Icons.Clip, stringResource(R.string.has_attachment), Modifier.size(14.dp), palette.faint)
                if (showAccount) Small(account.name)
                Small(shortTime(LocalContext.current, row.receivedAt))
            }
            Line(row.subject.ifEmpty { stringResource(R.string.no_subject) }, strong = true)
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                if (row.possibleSpam) {
                    Glyph(Icons.Spam, null, Modifier.size(16.dp))
                    Line(stringResource(R.string.possible_spam))
                }
                Line(row.preview, Modifier.weight(1f), faint = true)
            }
        }
    }
}

@Composable
fun SpamScreen(state: UiState, spam: List<InboxRow>, onBack: () -> Unit, onOpen: (InboxRow) -> Unit) {
    val accounts = state.accounts.associateBy { it.id }
    Column(Modifier.fillMaxSize().systemBarsPadding()) {
        Row(Modifier.padding(start = 6.dp, top = 8.dp, end = 6.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(Icons.Back, stringResource(R.string.back), onBack)
            Text(stringResource(R.string.spam), Modifier.semantics { heading() }, fontSize = 20.sp, fontWeight = Strong)
        }
        Problem(state)
        if (spam.isEmpty()) Text(stringResource(R.string.no_spam), Modifier.padding(16.dp), LocalPalette.current.faint)
        LazyColumn {
            items(spam, key = { "${it.account} ${it.thread}" }) { row ->
                // Every row here is spam, so there is no need to say it on each.
                accounts[row.account]?.let { SeenRow(row.copy(possibleSpam = false), it) { onOpen(row) } }
            }
        }
    }
}

@Composable
private fun SeenRow(row: InboxRow, account: Account, onOpen: () -> Unit) {
    val palette = LocalPalette.current
    Row(
        Modifier.fillMaxWidth().background(palette.background).clickable(onClick = onOpen).heightIn(min = 48.dp).padding(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        AccountBar(palette.account(account.color.toInt()), Modifier.height(21.dp))
        if (row.possibleSpam) Glyph(Icons.Spam, stringResource(R.string.possible_spam), Modifier.size(16.dp))
        Line(row.sender, Modifier.widthIn(max = 160.dp))
        Line(row.subject.ifEmpty { stringResource(R.string.no_subject) }, Modifier.weight(1f), faint = true)
        Small(shortTime(LocalContext.current, row.receivedAt))
    }
}

@Composable
private fun Line(text: String, modifier: Modifier = Modifier, strong: Boolean = false, faint: Boolean = false) = Text(
    text, modifier, if (faint) LocalPalette.current.faint else LocalPalette.current.ink,
    fontWeight = if (strong) Strong else FontWeight.Normal, maxLines = 1, overflow = TextOverflow.Ellipsis,
)

@Composable
private fun Small(text: String) = Text(text, color = LocalPalette.current.faint, fontSize = 12.sp, maxLines = 1)

/** Swipe right to archive, left to mark as read. Screen readers get both as actions. */
@Composable
private fun Swipeable(onArchive: () -> Unit, onSeen: (() -> Unit)?, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val palette = LocalPalette.current
    val offset = remember { Animatable(0f) }
    val scope = rememberCoroutineScope()
    val threshold = with(LocalDensity.current) { 100.dp.toPx() }
    val archive = stringResource(R.string.archive)
    val read = stringResource(R.string.mark_read)
    val drag = rememberDraggableState { delta ->
        val to = offset.value + delta
        scope.launch { offset.snapTo(if (onSeen == null) to.coerceAtLeast(0f) else to) }
    }
    Box(
        modifier.clipToBounds().semantics(mergeDescendants = true) {
            customActions = listOfNotNull(
                CustomAccessibilityAction(archive) { onArchive(); true },
                onSeen?.let { CustomAccessibilityAction(read) { it(); true } },
            )
        }.draggable(drag, Orientation.Horizontal, onDragStopped = {
            when {
                offset.value > threshold -> onArchive()
                offset.value < -threshold -> onSeen?.invoke()
            }
            offset.animateTo(0f)
        }),
    ) {
        if (offset.value != 0f) {
            val right = offset.value > 0
            Row(
                Modifier.matchParentSize().background(if (right) palette.accent else palette.button).padding(horizontal = 18.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp, if (right) Alignment.Start else Alignment.End),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val color = if (right) palette.onAccent else palette.ink
                Glyph(if (right) Icons.Archive else Icons.Check, null, tint = color)
                Text(if (right) archive else read, color = color, fontWeight = FontWeight.SemiBold)
            }
        }
        Box(Modifier.offset { IntOffset(offset.value.roundToInt(), 0) }) { content() }
    }
}
