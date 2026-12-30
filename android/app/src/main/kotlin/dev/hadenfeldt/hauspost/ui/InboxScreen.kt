package dev.hadenfeldt.hauspost.ui

import dev.hadenfeldt.hauspost.MOST_NEW
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.animation.core.animate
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.semantics.selected
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.pluralStringResource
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
import dev.hadenfeldt.hauspost.Halves
import dev.hadenfeldt.hauspost.Log
import dev.hadenfeldt.hauspost.R
import dev.hadenfeldt.hauspost.Swipe
import dev.hadenfeldt.hauspost.Swipes
import dev.hadenfeldt.hauspost.UiState
import kotlin.math.roundToInt
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import uniffi.hauspost.Account
import uniffi.hauspost.Category
import uniffi.hauspost.InboxRow
import uniffi.hauspost.MailException

@Composable
fun InboxScreen(
    state: UiState,
    onMenu: () -> Unit,
    onTab: (Long?) -> Unit,
    onRefresh: () -> Unit,
    onMore: () -> Unit,
    onOpen: (InboxRow) -> Unit,
    /** Also says whether the conversation has been read. */
    onSwipe: (InboxRow, Swipe, Boolean) -> Unit,
    onAllSeen: () -> Unit,
    onGroup: (Category) -> Unit,
    onCompose: () -> Unit,
    onDrafts: () -> Unit,
    /** To the page of an account whose sign-in was refused. */
    onAccount: (Long) -> Unit = {},
    /** Shows an account together with those already shown, or takes it away again. */
    onToggle: (Long) -> Unit = {},
    /** Changes between Priority and Other. */
    onOther: (Boolean) -> Unit = {},
    /** Shows a preview. Also says whether the conversation has been read. */
    onPeek: (InboxRow, Boolean) -> Unit = { _, _ -> },
    onSearch: () -> Unit = {},
    /** When everything that could be listed as read was received, also what is not listed yet. */
    onTimes: suspend () -> List<Long> = { emptyList() },
    /** Lists at least so many of the read ones. */
    onNeed: suspend (Int) -> Unit = {},
    /** The list is at its top again. */
    onTop: () -> Unit = {},
    list: LazyListState = rememberLazyListState(),
) {
    val palette = LocalPalette.current
    val accounts = state.accounts.associateBy { it.id }
    LaunchedEffect(state.other) {
        withFrameNanos {} // the one that shows the page
        Log.end("switch Priority and Other")
    }
    Box(Modifier.fillMaxSize().background(palette.background)) {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            Row(Modifier.padding(top = 6.dp, end = 3.dp), verticalAlignment = Alignment.CenterVertically) {
                FirstButton(Icons.Menu, stringResource(R.string.menu), onClick = onMenu)
                Text(stringResource(R.string.inbox), Modifier.weight(1f).semantics { heading() }, fontSize = 24.sp, lineHeight = 30.sp, letterSpacing = (-.5).sp, fontWeight = Strong)
                IconButton(Icons.Search, stringResource(R.string.search), onSearch)
            }
            if (state.accounts.size > 1) Tabs(state, onTab, onToggle)
            state.halves?.let { HalfSwitch(it, state.other, onOther) }
            val unsent = state.drafts.count { it.error != null }
            if (unsent > 0) Notice(pluralStringResource(R.plurals.messages_not_sent, unsent, unsent), onDrafts)
            Problems(state, onAccount)
            PullToRefreshBox(state.refreshing, onRefresh, Modifier.weight(1f)) {
                val bottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
                val scroll = rememberFastScroll(list)
                val atTop by remember(list) { derivedStateOf { !list.canScrollBackward && !list.isScrollInProgress } }
                if (atTop && !scroll.held) LaunchedEffect(Unit) { onTop() }
                val seen = state.pageSeen
                var times by remember(state.tabs, state.other, state.halves == null) { mutableStateOf(emptyList<Long>()) }
                if (scroll.visible) LaunchedEffect(seen) { times = onTimes() }
                // The rows above those that have been read. This has to match the list below.
                val above = 1 + listOf(state.halves != null && state.priority.sorting, state.page.size >= MOST_NEW, state.groups.isNotEmpty(), seen.isNotEmpty())
                    .count { it } + state.page.size
                val newLabel = stringResource(R.string.section_new)
                val dateMarks = rememberDateMarks()
                val marks = if (!scroll.visible || seen.isEmpty()) emptyList() else remember(seen, times, above, state.page.isEmpty()) {
                    val dates = dateMarks(if (times.size > seen.size) times else seen.map { it.receivedAt }, above)
                    // The heading belongs to the first one, unless there is new mail above it.
                    if (state.page.isEmpty()) dates.mapIndexed { i, mark -> if (i == 0) mark.copy(first = 0) else mark }
                    else listOf(ScrollMark(newLabel, 0)) + dates.mapIndexed { i, mark -> if (i == 0) mark.copy(first = above - 1) else mark }
                }
                FastScroll(scroll, marks, end = above + maxOf(times.size, seen.size), loaded = above + seen.size, Modifier.padding(bottom = bottom + 88.dp), { onNeed(it - above + 1) }) {
                LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(bottom = bottom + 88.dp)) {
                    if (state.halves != null && state.priority.sorting) item("sorting") {
                        Text(stringResource(R.string.sorting_mail), Modifier.padding(horizontal = Edge, vertical = 8.dp), palette.faint, fontSize = 13.sp)
                    }
                    if (state.page.isEmpty()) item("nothing") {
                        val none = state.pageSeen.isEmpty() && state.groups.isEmpty() && (state.halves == null || state.halves.run { priority + other } == 0 && state.seen.isEmpty() && state.seenRest.isEmpty())
                        Nothing(if (none) R.string.empty_inbox else if (state.halves == null && state.groups.isNotEmpty()) R.string.nothing_new_in_primary else R.string.nothing_new, state.checked)
                    } else {
                        // One sheet, in pieces.
                        val older = state.page.size >= MOST_NEW
                        item("new") {
                            Box(Modifier.padding(top = 6.dp).sheet(last = false)) {
                                Section(stringResource(R.string.section_new), inSheet = true) { SmallButton(R.string.mark_all_read, Icons.AllRead, onAllSeen) }
                            }
                        }
                        itemsIndexed(state.page, key = { _, it -> "n${it.account} ${it.thread}" }) { i, row ->
                            val account = accounts[row.account] ?: return@itemsIndexed
                            val last = i == state.page.lastIndex && !older && state.groups.isEmpty()
                            Box(Modifier.animateItem().sheet(first = false, last).padding(bottom = if (last) 4.dp else 0.dp)) {
                                Swipeable(state.swipes, seen = false, onSwipe = { onSwipe(row, it, false) }) {
                                    NewRow(row, account, showAccount = state.tabs.size != 1 && accounts.size > 1, { onPeek(row, false) }, inSheet = true) { onOpen(row) }
                                }
                            }
                        }
                        if (older) item("older") {
                            Text(
                                stringResource(R.string.newest_only, MOST_NEW), Modifier.sheet(first = false, last = state.groups.isEmpty()).fillMaxWidth().padding(12.dp), palette.faint, fontSize = 13.sp,
                            )
                        }
                    }
                    if (state.groups.isNotEmpty()) item("groups") {
                        Column(Modifier.sheet(first = state.page.isEmpty()).padding(vertical = 4.dp)) {
                            if (state.page.isNotEmpty()) HorizontalDivider(Modifier.padding(horizontal = Edge - Rim), color = palette.line)
                            state.groups.forEach { (group, count) -> GroupLine(group, count, state.groupSenders[group].orEmpty(), alone = state.page.isEmpty()) { onGroup(group) } }
                        }
                    }
                    if (state.pageSeen.isNotEmpty()) {
                        item("seen") { Section(stringResource(R.string.section_seen)) }
                        items(state.pageSeen, key = { "s${it.account} ${it.thread}" }) { row ->
                            val account = accounts[row.account] ?: return@items
                            Swipeable(state.swipes, seen = true, onSwipe = { onSwipe(row, it, true) }, Modifier.animateItem()) {
                                SeenRow(row, account, onPeek = { onPeek(row, true) }) { onOpen(row) }
                            }
                        }
                        item("more") { LaunchedEffect(state.pageSeen.size) { onMore() } }
                    }
                }
                }
            }
        }
        // The list goes out below, rather than being cut off.
        val fade = 40.dp + WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
        Box(Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(fade).background(Brush.verticalGradient(listOf(palette.background.copy(alpha = 0f), palette.background))))
        if (state.senders.isNotEmpty()) {
            val bottom by animateDpAsState(if (state.toast == null) 20.dp else 88.dp, label = "write")
            val shape = RoundedCornerShape(SheetCorner)
            Box(
                Modifier.align(Alignment.BottomEnd).navigationBarsPadding().padding(end = 16.dp).offset { IntOffset(0, -bottom.roundToPx()) }.size(60.dp)
                    .shadow(10.dp, shape).clip(shape).background(palette.accent).clickable(role = Role.Button, onClick = onCompose),
                Alignment.Center,
            ) { Glyph(Icons.Pen, stringResource(R.string.new_message), Modifier.size(26.dp), palette.onAccent) }
        }
    }
}

/** Where the new mail would be. */
@Composable
private fun Nothing(text: Int, checked: Long?) = Column(Modifier.padding(start = Edge, end = Edge, top = 26.dp, bottom = 16.dp)) {
    Text(stringResource(text), Modifier.semantics { heading() }, fontSize = 34.sp, lineHeight = 40.sp, letterSpacing = (-1.1).sp, fontWeight = Strong)
    val context = LocalContext.current
    val today = checked != null && Instant.ofEpochSecond(checked).atZone(ZoneId.systemDefault()).toLocalDate() == LocalDate.now()
    if (checked != null) Text(if (today) stringResource(R.string.checked_at, shortTime(context, checked)) else stringResource(R.string.last_checked, longTime(context, checked)), Modifier.padding(top = 4.dp), LocalPalette.current.faint)
}

val Category.title
    get() = when (this) {
        Category.PRIMARY -> R.string.primary
        Category.UPDATES -> R.string.updates
        Category.PROMOTIONS -> R.string.promotions
    }

/** Another group with new mail, and who wrote it. In the same columns as mail that has been read. */
@Composable
private fun GroupLine(group: Category, count: Int, senders: List<String>, alone: Boolean, onOpen: () -> Unit) = Row(
    Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onOpen).heightIn(min = 48.dp).padding(start = Edge - Rim + if (alone) 0.dp else 16.dp, end = Edge - Rim),
    verticalAlignment = Alignment.CenterVertically,
) {
    val palette = LocalPalette.current
    Text(stringResource(group.title), Modifier.width(nameWidth()), fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
    Text(senders.joinToString(), Modifier.weight(1f), palette.faint, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
    Text("$count", Modifier.padding(start = 10.dp, end = 4.dp), palette.soft, fontSize = 13.sp, fontWeight = FontWeight.Medium)
    Glyph(Icons.Forward, null, Modifier.size(16.dp).offset(x = 3.dp), palette.faint)
}

/** Of the names in a list with one line for each mail. The same in every row, so that the subjects line up. Large text gets more, but not all of it. */
@Composable
private fun nameWidth() = with(LocalDensity.current) { 14.sp.toDp() * 8.1f }.coerceAtMost(160.dp)

/** What is new in Updates or Promotions, of the tab the inbox is on. */
@Composable
fun GroupScreen(
    state: UiState, group: Category, onBack: () -> Unit,
    onOpen: (InboxRow) -> Unit, onSwipe: (InboxRow, Swipe, Boolean) -> Unit, onAllSeen: () -> Unit, onArchiveAll: () -> Unit,
    onPeek: (InboxRow, Boolean) -> Unit = { _, _ -> }, list: LazyListState = rememberLazyListState(),
    onTab: (Long?) -> Unit = {}, onToggle: (Long) -> Unit = {},
) {
    val accounts = state.accounts.associateBy { it.id }
    Column(Modifier.fillMaxSize().systemBarsPadding()) {
        TopBar(group.title, onBack)
        // Those of the inbox, but their numbers are not of this group.
        if (accounts.size > 1) Tabs(state.copy(counts = emptyMap()), onTab, onToggle)
        Problems(state)
        if (state.grouped.isEmpty()) {
            Text(stringResource(if (state.loadingList) R.string.loading_message else R.string.nothing_new), Modifier.padding(Edge), LocalPalette.current.faint)
        } else {
            LazyColumn(state = list, contentPadding = PaddingValues(bottom = 72.dp)) { // room for the message about what was done
                item("new") {
                    Box(Modifier.padding(top = 6.dp).sheet(last = false)) {
                        Section(stringResource(R.string.section_new), inSheet = true) {
                            SmallButton(R.string.mark_all_read, Icons.AllRead, onAllSeen)
                            SmallButton(R.string.archive_all, null, onArchiveAll)
                        }
                    }
                }
                itemsIndexed(state.grouped, key = { _, it -> "${it.account} ${it.thread}" }) { i, row ->
                    val account = accounts[row.account] ?: return@itemsIndexed
                    val last = i == state.grouped.lastIndex
                    Box(Modifier.animateItem().sheet(first = false, last).padding(bottom = if (last) 4.dp else 0.dp)) {
                        Swipeable(state.swipes, seen = false, onSwipe = { onSwipe(row, it, false) }) {
                            NewRow(row, account, showAccount = state.tabs.size != 1 && accounts.size > 1, { onPeek(row, false) }, inSheet = true) { onOpen(row) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SmallButton(text: Int, icon: ImageVector?, onClick: () -> Unit) = TextButton(onClick) {
    val color = LocalPalette.current.soft
    if (icon != null) Glyph(icon, null, Modifier.padding(end = 6.dp).size(18.dp), color)
    Text(stringResource(text), color = color, fontSize = 13.5.sp, fontWeight = Firm)
}

@Composable
internal fun SmallButton(text: Int, onClick: () -> Unit) = TextButton(onClick) {
    Text(stringResource(text), color = LocalPalette.current.accent, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
}

@Composable
internal fun Tabs(state: UiState, onTab: (Long?) -> Unit, onToggle: ((Long) -> Unit)?) {
    val palette = LocalPalette.current
    val together = stringResource(R.string.show_together)
    val tabs = listOf(Triple(null, stringResource(R.string.tab_all), null)) +
        state.accounts.map { Triple(it.id, it.name, palette.account(it.color.toInt())) }
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = Rim)) {
        tabs.forEach { (id, name, color) ->
            val on = if (id == null) state.tabs.isEmpty() else id in state.tabs
            Row(
                Modifier.clip(RoundedCornerShape(12.dp)).semantics { selected = on }
                    .combinedClickable(role = Role.Tab, onLongClickLabel = together.takeIf { id != null && onToggle != null }, onLongClick = if (id != null && onToggle != null) ({ onToggle(id) }) else null) { onTab(id) }
                    .heightIn(min = 48.dp).widthIn(min = 48.dp)
                    // A line in the color of the account says that it is shown.
                    .drawBehind {
                        if (!on) return@drawBehind
                        val height = 2.5.dp.toPx()
                        drawRoundRect(color ?: palette.ink, Offset(12.dp.toPx(), size.height - 4.dp.toPx() - height), Size(size.width - 24.dp.toPx(), height), CornerRadius(height / 2))
                    }.padding(horizontal = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(7.dp), verticalAlignment = Alignment.CenterVertically,
            ) {
                if (color != null) AccountBar(color, Modifier.height(14.dp))
                Text(name, color = if (on) palette.ink else palette.faint, fontWeight = if (on) Strong else Firm, maxLines = 1)
                state.counts[id]?.takeIf { it > 0 }?.let { Text("$it", color = palette.faint, fontSize = 12.5.sp, fontWeight = FontWeight.Medium) }
            }
        }
    }
}

/** The same for a list that has mail of every account, here one [of] each. The numbers count what is in the list. Null if that is not known. */
@Composable
internal fun ListTabs(state: UiState, of: List<Long>?, onTab: (Long?) -> Unit, onToggle: (Long) -> Unit) {
    if (state.accounts.size < 2 || of?.isEmpty() == true) return
    Tabs(state.copy(tabs = state.listTabs, counts = of?.run { groupingBy<Long, Long?> { it }.eachCount() + (null to size) }.orEmpty()), onTab, onToggle)
}

/** Whether mail of this account is shown there. */
internal fun UiState.lists(account: Long) = listTabs.isEmpty() || account in listTabs

/** Priority and Other are two pages. The number of the other one is always in sight, so that it is not forgotten. */
@Composable
private fun HalfSwitch(halves: Halves, other: Boolean, onOther: (Boolean) -> Unit) =
    Choices(if (other) 1 else 0, 2, Modifier.padding(horizontal = Rim), Role.Tab, { onOther(it == 1) }) { i, on ->
        val palette = LocalPalette.current
        val count = if (i == 0) halves.priority else halves.other
        ChoiceText(stringResource(if (i == 0) R.string.priority else R.string.other), on)
        if (count > 0) Text("$count", color = if (on) palette.soft else palette.faint, fontSize = 12.5.sp, fontWeight = FontWeight.Medium, maxLines = 1)
    }

@Composable
internal fun ChoiceText(text: String, on: Boolean) =
    Text(text, color = if (on) LocalPalette.current.ink else LocalPalette.current.faint, fontWeight = if (on) Strong else Firm, maxLines = 1, overflow = TextOverflow.Ellipsis)

/** One of a few, side by side. A thumb slides to the one that is chosen. Neutral, because the colors say other things. */
@Composable
internal fun Choices(chosen: Int, count: Int, modifier: Modifier = Modifier, role: Role, onChoose: (Int) -> Unit, content: @Composable RowScope.(Int, Boolean) -> Unit) {
    val palette = LocalPalette.current
    val at by animateFloatAsState(chosen.toFloat(), tween(220, easing = FastOutSlowInEasing), label = "thumb")
    Row(
        modifier.fillMaxWidth().selectableGroup().drawBehind {
            val (track, gap) = 3.dp.toPx() to 3.dp.toPx()
            val corner = 14.dp.toPx()
            drawRoundRect(palette.well, Offset(0f, track), Size(size.width, size.height - 2 * track), CornerRadius(corner))
            val width = size.width / count
            val x = if (layoutDirection == LayoutDirection.Rtl) size.width - (at + 1) * width else at * width
            drawRoundRect(palette.thumb, Offset(x + gap, track + gap), Size(width - 2 * gap, size.height - 2 * (track + gap)), CornerRadius(corner - gap))
        },
    ) {
        repeat(count) { i ->
            val on = i == chosen
            Row(
                Modifier.weight(1f).clip(RoundedCornerShape(14.dp)).selectable(on, role = role) { onChoose(i) }.heightIn(min = 48.dp).padding(horizontal = 8.dp),
                Arrangement.spacedBy(7.dp, Alignment.CenterHorizontally), Alignment.CenterVertically,
            ) { content(i, on) }
        }
    }
}

/** What keeps mail from arriving. Being offline is no fault, so it stays quiet. */
@Composable
internal fun Problems(state: UiState, onAccount: ((Long) -> Unit)? = null) {
    val faults = state.problems.filterValues { it !is MailException.Offline }
    state.accounts.forEach { account ->
        when (val problem = faults[account.id]) {
            null -> Unit
            is MailException.AuthFailed -> Notice(stringResource(R.string.status_auth, account.name), onAccount?.let { { it(account.id) } })
            else -> Notice(stringResource(R.string.status_other, account.name, problem.words))
        }
    }
    val offline = state.accounts.filter { state.problems[it.id] is MailException.Offline }
    if (offline.isNotEmpty()) {
        Text(
            if (offline.size == state.accounts.size) stringResource(R.string.status_offline) else stringResource(R.string.status_offline_some, offline.joinToString { it.name }), Modifier.fillMaxWidth().padding(horizontal = Edge, vertical = 6.dp),
            LocalPalette.current.faint, fontSize = 13.sp,
        )
    }
}

/** Something that went wrong, and the way to what can be done about it. */
@Composable
private fun Notice(text: String, onOpen: (() -> Unit)? = null) {
    val palette = LocalPalette.current
    Row(
        Modifier.padding(horizontal = Rim, vertical = 3.dp).fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(palette.button).then(if (onOpen != null) Modifier.clickable(role = Role.Button, onClick = onOpen) else Modifier)
            .heightIn(min = 52.dp).padding(horizontal = Edge - Rim, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        Glyph(Icons.Warning, null, tint = palette.danger)
        Text(text, Modifier.weight(1f), fontWeight = FontWeight.SemiBold, maxLines = 3, overflow = TextOverflow.Ellipsis)
        if (onOpen != null) Text(stringResource(R.string.open), color = palette.accent, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
internal fun Section(title: String, inSheet: Boolean = false, action: @Composable () -> Unit = {}) {
    val palette = LocalPalette.current
    Row(Modifier.fillMaxWidth().heightIn(min = if (inSheet) 44.dp else 40.dp).padding(start = if (inSheet) Edge - Rim else Edge), verticalAlignment = Alignment.CenterVertically) {
        Text(title, Modifier.weight(1f).semantics { heading() }, if (inSheet) palette.ink else palette.faint, fontSize = 13.5.sp, fontWeight = Strong)
        action()
    }
}

/** [seen] is for lists where read and unread are mixed. [due] stands in place of the time when the mail came. */
@Composable
internal fun NewRow(
    row: InboxRow, account: Account, showAccount: Boolean, onPeek: (() -> Unit)? = null, seen: Boolean? = null, sent: Boolean = false, due: String? = null, inSheet: Boolean = false, onOpen: () -> Unit,
) {
    val palette = LocalPalette.current
    val unread = stringResource(R.string.unread)
    Row(
        Modifier.fillMaxWidth().isRow(row).background(if (inSheet) palette.raised else palette.background).semantics { if (seen == false) stateDescription = unread }.opens(onPeek, onOpen)
            .height(IntrinsicSize.Min).padding(horizontal = if (inSheet) Edge - Rim else Edge).padding(top = 8.dp, bottom = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        val sender = knownName(row.sender, row.address, row.possibleSpam)
        val color = palette.account(account.color.toInt())
        AccountBar(color, Modifier.fillMaxHeight().padding(vertical = 3.dp))
        Picture(sender, row.address, 40.dp, row.possibleSpam)
        Column(Modifier.weight(1f)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.weight(1f), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                    Text(
                        if (sent) stringResource(R.string.to_whom, sender) else sender, Modifier.weight(1f, fill = false), if (seen == true) palette.soft else palette.ink,
                        fontSize = 16.sp, fontWeight = if (seen == true) Firm else Strongest, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                    if (row.messages > 1u) Messages(row.messages)
                }
                if (row.hasAttachment) Clip()
                if (showAccount) Text(account.name, color = color, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                if (due != null) Text(due, color = palette.accent, fontSize = 12.sp, maxLines = 1) else Small(shortTime(LocalContext.current, row.receivedAt))
            }
            Text(
                row.subject.ifEmpty { stringResource(R.string.no_subject) }, color = if (seen == true) palette.faint else palette.ink,
                lineHeight = 20.sp, fontWeight = if (seen == true) FontWeight.Normal else FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                if (row.possibleSpam) {
                    Glyph(Icons.Spam, null, Modifier.size(16.dp))
                    Line(stringResource(R.string.possible_spam))
                }
                Text(row.preview, Modifier.weight(1f), palette.faint, fontSize = 14.sp, lineHeight = 19.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/** How many there are in a conversation. Framed, so that it does not look like how many are unread. */
@Composable
private fun Messages(count: UInt) {
    val palette = LocalPalette.current
    val words = pluralStringResource(R.plurals.messages, count.toInt(), count.toInt())
    Text(
        "$count", Modifier.semantics { contentDescription = words }.border(1.dp, palette.faint.copy(alpha = .55f), RoundedCornerShape(5.dp)).widthIn(min = 16.dp).padding(horizontal = 4.dp),
        palette.soft, fontSize = 11.sp, lineHeight = 15.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center, maxLines = 1,
    )
}

/** One line. */
@Composable
internal fun SeenRow(row: InboxRow, account: Account, suspicious: Boolean = row.possibleSpam, onPeek: (() -> Unit)? = null, onOpen: () -> Unit) {
    val palette = LocalPalette.current
    Row(
        Modifier.fillMaxWidth().isRow(row).background(palette.background).opens(onPeek, onOpen).heightIn(min = 48.dp).padding(horizontal = Edge),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        AccountBar(palette.account(account.color.toInt()), Modifier.height(12.dp).alpha(.85f))
        Text(
            knownName(row.sender, row.address, suspicious), Modifier.padding(start = 12.dp).width(nameWidth()).padding(end = 8.dp), palette.soft,
            fontSize = 14.sp, fontWeight = Firm, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
        if (row.possibleSpam) Glyph(Icons.Spam, stringResource(R.string.possible_spam), Modifier.padding(end = 6.dp).size(16.dp))
        Text(row.subject.ifEmpty { stringResource(R.string.no_subject) }, Modifier.weight(1f).padding(end = 8.dp), palette.faint, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (row.hasAttachment) Box(Modifier.padding(end = 8.dp)) { Clip() }
        Small(shortTime(LocalContext.current, row.receivedAt))
    }
}

@Composable
private fun Line(text: String, modifier: Modifier = Modifier, faint: Boolean = false) = Text(
    text, modifier, if (faint) LocalPalette.current.faint else LocalPalette.current.ink,
    maxLines = 1, overflow = TextOverflow.Ellipsis,
)

@Composable
internal fun Clip() = Glyph(Icons.Clip, stringResource(R.string.has_attachment), Modifier.size(14.dp), LocalPalette.current.faint)

@Composable
private fun Small(text: String) = Text(text, color = LocalPalette.current.faint, fontSize = 12.sp, maxLines = 1)

/** A tap opens it, and a long press shows a preview. */
@Composable
private fun Modifier.opens(onPeek: (() -> Unit)?, onOpen: () -> Unit) =
    combinedClickable(onLongClickLabel = stringResource(R.string.preview).takeIf { onPeek != null }, onLongClick = onPeek, onClick = onOpen)

/** What a swipe shows underneath, for mail that is read or not. */
private fun Swipe.label(seen: Boolean) = when (this) {
    Swipe.Archive -> R.string.archive
    Swipe.Delete -> R.string.delete
    Swipe.Read -> if (seen) R.string.mark_unread else R.string.mark_read
    Swipe.Snooze -> R.string.snooze
    Swipe.Spam -> R.string.spam
    Swipe.None -> null
}

private fun Swipe.icon(seen: Boolean) = when (this) {
    Swipe.Archive -> Icons.Archive
    Swipe.Delete -> Icons.Delete
    Swipe.Snooze -> Icons.Clock
    Swipe.Spam -> Icons.Spam
    Swipe.Read, Swipe.None -> if (seen) Icons.Unread else Icons.Check
}

/** Screen readers get every action by name, whatever is chosen for the swipes. */
@Composable
private fun Swipeable(swipes: Swipes, seen: Boolean, onSwipe: (Swipe) -> Unit, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val palette = LocalPalette.current
    var offset by remember { mutableFloatStateOf(0f) }
    val scope = rememberCoroutineScope()
    var settling by remember { mutableStateOf<Job?>(null) }
    val threshold = with(LocalDensity.current) { 100.dp.toPx() }
    val now by rememberUpdatedState(swipes)
    val labels = Swipe.entries.mapNotNull { swipe -> swipe.label(seen)?.let { swipe to stringResource(it) } }
    val drag = rememberDraggableState { delta ->
        offset = (offset + delta)
            .coerceIn(if (now.left == Swipe.None) 0f else Float.NEGATIVE_INFINITY, if (now.right == Swipe.None) 0f else Float.POSITIVE_INFINITY)
    }
    Box(
        modifier.clipToBounds().semantics(mergeDescendants = true) {
            customActions = labels.map { (swipe, label) -> CustomAccessibilityAction(label) { onSwipe(swipe); true } }
        }.draggable(drag, Orientation.Horizontal, onDragStarted = { settling?.cancel() }, onDragStopped = {
            when {
                offset > threshold -> onSwipe(now.right)
                offset < -threshold -> onSwipe(now.left)
            }
            settling = scope.launch { animate(offset, 0f) { value, _ -> offset = value } }
        }),
    ) {
        if (offset != 0f) {
            val right = offset > 0
            val swipe = if (right) swipes.right else swipes.left
            val (background, color) = when (swipe) {
                Swipe.Archive -> palette.accent to palette.onAccent
                Swipe.Delete -> palette.danger to palette.onAccent
                else -> palette.button to palette.ink
            }
            Row(
                Modifier.matchParentSize().background(background).padding(horizontal = 18.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp, if (right) Alignment.Start else Alignment.End),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Glyph(swipe.icon(seen), null, tint = color)
                swipe.label(seen)?.let { Text(stringResource(it), color = color, fontWeight = FontWeight.SemiBold) }
            }
        }
        Box(Modifier.offset { IntOffset(offset.roundToInt(), 0) }) { content() }
    }
}
