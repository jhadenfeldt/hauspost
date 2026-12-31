package dev.hadenfeldt.hauspost.ui

import androidx.compose.runtime.SideEffect
import android.Manifest
import android.annotation.SuppressLint
import android.content.Intent
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.material3.DrawerValue
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ModalNavigationDrawer
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDrawerState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.tween
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.key
import dev.hadenfeldt.hauspost.OpenConversation
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import dev.hadenfeldt.hauspost.OpenFolders
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.net.toUri
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.LocalActivity
import androidx.activity.enableEdgeToEdge
import androidx.compose.ui.graphics.toArgb
import androidx.core.graphics.drawable.toDrawable
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.hadenfeldt.hauspost.Contacts
import dev.hadenfeldt.hauspost.Delivery
import dev.hadenfeldt.hauspost.Files
import dev.hadenfeldt.hauspost.MailViewModel
import dev.hadenfeldt.hauspost.Move
import dev.hadenfeldt.hauspost.Notifier
import dev.hadenfeldt.hauspost.R
import dev.hadenfeldt.hauspost.Toast
import dev.hadenfeldt.hauspost.UiState
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.hauspost.Account
import uniffi.hauspost.Folder
import uniffi.hauspost.MailException
import uniffi.hauspost.OwnFolder

/** The bars of Android, and what is behind the app while it draws, have to match when the app is not as bright as the system. */
@Composable
private fun FitWindow() {
    val activity = LocalActivity.current as? ComponentActivity ?: return
    val palette = LocalPalette.current
    LaunchedEffect(activity, palette.dark, palette.background) {
        val clear = android.graphics.Color.TRANSPARENT
        // The scrim is for the buttons of Android, below which mail scrolls.
        val scrim = palette.background.copy(alpha = .8f).toArgb()
        activity.enableEdgeToEdge(SystemBarStyle.auto(clear, clear) { palette.dark }, SystemBarStyle.auto(scrim, scrim) { palette.dark })
        activity.window.setBackgroundDrawable(palette.background.toArgb().toDrawable())
    }
}

@Composable
fun HauspostApp(model: MailViewModel) {
    val state by model.state.collectAsStateWithLifecycle()
    val useContacts = askForContacts(model::useContacts)
    val places = rememberPlaces()
    HauspostTheme(state.look) {
        FitWindow()
        CompositionLocalProvider(LocalContacts provides state.contacts) { Box(Modifier.fillMaxSize().background(LocalPalette.current.background)) {
            val adding = state.adding
            val open = state.open
            val composing = model.composing
            val folder = state.folder
            val group = state.group
            val search = state.search
            // Opened anew, these start at the top.
            SideEffect {
                if (search == null) places.forget("search")
                if (group == null) places.forget("group")
                if (folder == null) places.forget("folder")
            }
            when {
                !state.ready -> Unit
                adding != null || state.accounts.isEmpty() -> {
                    LaunchedEffect(adding == null) { if (adding == null) model.startAdding() }
                    if (adding != null) {
                        val leave = state.accounts.isNotEmpty()
                        BackHandler(enabled = leave || adding.step == 2, onBack = model::stepBack)
                        AddAccountScreen(adding, canClose = leave, model::edit, model::nextStep, model::stepBack, model::stopAdding, model::startInBrowser)
                    }
                }
                composing != null -> {
                    BackHandler(onBack = model::closeDraft)
                    ComposeScreen(
                        composing, state.accounts, state.senders, model::write, model::lookUp,
                        onClose = model::closeDraft, onDiscard = model::discardDraft, onSend = { model.send() },
                        onContacts = { useContacts.ask() }.takeIf { state.offerContacts },
                        attaching = composing.draft.id in model.attaching, model::attach, model::detach, onSendAt = model::send,
                    )
                }
                else -> Pages(open) { shown ->
                    if (shown != null) OpenMail(shown, state, model) else Lists(state, model, places, useContacts)
                }
            }
            state.peek?.takeIf { open == null && composing == null }?.let { peek ->
                val row = peek.row
                val account = state.accounts.find { it.id == row.account } ?: return@let
                fun and(act: () -> Unit) = { model.closePeek(); act() }
                PeekCard(
                    peek, account, model::closePeek, onOpen = { model.open(row) },
                    onReply = and { model.replyTo(row.account, row.thread, all = false) }.takeIf { state.senders.isNotEmpty() },
                    onArchive = and { model.archive(row.account, row.thread) }, onRead = and { model.markSeen(row, !peek.seen) },
                    onPriority = { model.closePeek(); model.choosePriority(row.account, row.thread, it) },
                    onSnooze = and { model.chooseSnooze(row.account, row.thread) },
                )
            }
            state.snoozing?.let { chosen ->
                WhenDialog(R.string.snooze_until, model::stopChoosing, chosen.until?.let { R.string.put_back to { model.snooze(null) } }, onPick = model::snooze)
            }
            state.toast?.takeIf { composing == null }?.let {
                val aboveReply = if (open != null && !open.setAside && state.senders.isNotEmpty()) ReplyBarHeight else 0.dp
                ToastBar(it, onUndo = { model.undo(it) }, onGone = { model.dismiss(it) }, Modifier.align(Alignment.BottomCenter).padding(bottom = aboveReply))
            }
        } }
    }
}

/** The lists, or the [open] conversation over them. Null stands for the lists. */
@Composable
internal fun Pages(open: OpenConversation?, page: @Composable (OpenConversation?) -> Unit) {
    val rows = remember { Rows() }
    val progress = remember { Animatable(if (open != null) 1f else 0f) }
    // Still there while it goes back to its row.
    var last by remember { mutableStateOf(open) }
    if (open != null) SideEffect { last = open }
    LaunchedEffect(open != null) {
        if (open != null) progress.animateTo(1f, tween(360, easing = CubicBezierEasing(.2f, 0f, 0f, 1f)))
        else {
            progress.animateTo(0f, tween(320, easing = CubicBezierEasing(.45f, 0f, .15f, 1f)))
            last = null
        }
    }
    val moving by remember { derivedStateOf { progress.value < 1f } }
    val shown = open ?: last
    val closing = rememberUpdatedState(open == null)
    val opening = remember(shown?.account, shown?.thread) {
        // Opening marks it as read, which moves its row at once. It still comes from where it was tapped.
        val tapped = shown?.let { rows.find(it.account, it.thread) }
        Opening({ progress.value }) { if (closing.value) shown?.let { rows.find(it.account, it.thread) } else tapped }
    }
    CompositionLocalProvider(LocalRows provides rows, LocalOpening provides opening) {
        if (open == null || moving) key("lists") { Layer(open == null) { page(null) } }
        if (shown != null) key("mail") { Layer(open != null) { page(shown) } }
    }
}

@Composable
private fun OpenMail(open: OpenConversation, state: UiState, model: MailViewModel) {
    BackHandler(enabled = state.open != null, onBack = model::closeConversation)
    val account = state.accounts.find { it.id == open.account } ?: return
    val context = LocalContext.current
    open.fileToOpen?.let { LaunchedEffect(it) { model.fileOpened(Files.open(context, it.file, it.kind)) } }
    ConversationScreen(
        open, account, model::closeConversation,
        onReply = model::reply.takeIf { state.senders.isNotEmpty() && !open.setAside },
        onSpam = { model.markSpam(open.account, open.thread, open.from) },
        onNotSpam = { model.markNotSpam(open.account, open.thread) },
        onArchive = { model.archive(open.account, open.thread) },
        onDelete = { model.delete(open.account, open.thread, open.from) },
        onSort = model::sortSender, state.categories,
        onPriority = { model.choosePriority(open.account, open.thread, it) }, onUnsubscribe = model::unsubscribe,
        onFile = model::openFile, onSaveFile = model::saveFile, onForward = model::forward,
        folders = state.folders, onMove = model::move, onImages = model::alwaysShowImages, onSnooze = { model.chooseSnooze(open.account, open.thread) },
        onAnswer = model::answerInvitation,
    )
}

/** Whatever is under an open conversation. */
@Composable
private fun Lists(state: UiState, model: MailViewModel, places: Places, useContacts: AskForContacts) {
    val folder = state.folder
    val group = state.group
    val search = state.search
    when {
        search != null -> {
            BackHandler(onBack = model::closeSearch)
            SearchScreen(
                state, search, model.searchText, model::search, model::searchIn, onBack = model::closeSearch, model::open, model::peek,
                onAgain = model::searchAgain, places.at("search", "${search.words} ${search.attached} ${search.account}"),
            )
        }
        folder != null -> {
            BackHandler(onBack = model::closeFolder)
            FolderScreen(state, folder, onBack = model::closeFolder, model::open, onMore = model::loadMoreOfFolder, places.at("folder", "${state.listTabs.sorted()}"), model::showListTab, model::toggleListTab)
        }
        state.accounts.any { it.id == state.editing } -> {
            val account = state.accounts.first { it.id == state.editing }
            AccountScreen(account, onBack = { model.editAccount(null) }, model::saveAccount, onRemove = { model.removeAccount(account.id) }, canSort = state.categories.isNotEmpty(), hasPriority = state.priority.ready, sentAs = state.senders.firstOrNull { it.account == account.id }?.name, refused = state.problems[account.id] is MailException.AuthFailed, onSignIn = { model.signInAgain(account) })
        }
        state.delivery != null -> {
            BackHandler { model.showNotifications(false) }
            Notifications(state, model)
        }
        state.log != null -> {
            BackHandler { model.showLog(false) }
            LogScreen(state.log.orEmpty(), onBack = { model.showLog(false) }, model::shareLog, model::clearLog, state.measuring, model::measure)
        }
        state.showInboxSettings -> {
            BackHandler { model.showInboxSettings(false) }
            InboxSettingsScreen(state.swipes, state.categories, state.priority, onBack = { model.showInboxSettings(false) }, model::choose, model::showCategory, model::downloadModel, model::removeModel)
        }
        state.showAppearance -> {
            BackHandler { model.showAppearance(false) }
            AppearanceScreen(state.look, onBack = { model.showAppearance(false) }, model::choose)
        }
        state.showSettings -> {
            BackHandler { model.showSettings(false) }
            SettingsScreen(
                Delivery.of(LocalContext.current), state.accounts, state.contacts != null, useContacts.refused, onBack = { model.showSettings(false) },
                onInbox = { model.showInboxSettings(true) }, onNotifications = { model.showNotifications(true) }, theme = state.look.theme, onAppearance = { model.showAppearance(true) },
                onContacts = { if (it) useContacts.ask() else model.useContacts(false) },
                onAccount = { model.editAccount(it.id) }, onLog = { model.showLog(true) },
            )
        }
        state.showDrafts -> {
            BackHandler { model.showDrafts(false) }
            DraftsScreen(state, onBack = { model.showDrafts(false) }, model::openDraft, model::reschedule, model::showListTab, model::toggleListTab)
        }
        state.showSnoozed -> {
            BackHandler { model.showSnoozed(false) }
            SnoozedScreen(state, onBack = { model.showSnoozed(false) }, model::open, model::peek, model::showListTab, model::toggleListTab)
        }
        group != null -> {
            BackHandler { model.showGroup(null) }
            GroupScreen(
                state, group, onBack = { model.showGroup(null) }, model::open, model::swipe,
                onAllSeen = model::markGroupSeen, onArchiveAll = model::archiveGroup, onPeek = model::peek, places.at("group", "${state.tabs.sorted()}"), model::showTab, model::toggleTab,
            )
        }
        else -> {
            AskOnce()
            Home(state, model, places)
        }
    }
}

private class AskForContacts(val refused: Boolean, val ask: () -> Unit)

/** Android asks the user at most twice. After that, only its settings can change it. */
@Composable
private fun askForContacts(onAnswer: (Boolean) -> Unit): AskForContacts {
    val context = LocalContext.current
    var refused by remember { mutableStateOf(false) }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        refused = !it
        onAnswer(it)
    }
    LifecycleResumeEffect(Unit) { // the user may come back from Android's settings
        if (Contacts.allowed(context)) refused = false
        onPauseOrDispose {}
    }
    return AskForContacts(refused) { launcher.launch(Manifest.permission.READ_CONTACTS) }
}

/** Asks to show notifications when the inbox first appears, which is when it makes sense. */
@Composable
private fun AskOnce() {
    val context = LocalContext.current
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    LaunchedEffect(Unit) {
        @SuppressLint("InlinedApi") // shouldAsk is false on versions without it
        if (Delivery.shouldAsk(context)) ask.launch(Manifest.permission.POST_NOTIFICATIONS)
    }
}

@Composable
private fun Notifications(state: UiState, model: MailViewModel) {
    val context = LocalContext.current
    var allowed by remember { mutableStateOf(Delivery.allowed(context)) }
    var unrestricted by remember { mutableStateOf(Delivery.unrestricted(context)) }
    LifecycleResumeEffect(Unit) { // the user may come back from Android's settings
        allowed = Delivery.allowed(context)
        unrestricted = Delivery.unrestricted(context)
        onPauseOrDispose {}
    }
    @SuppressLint("BatteryLife") // the user has chosen a connection that stays open
    fun unrestrict() = context.startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, "package:${context.packageName}".toUri()))
    NotificationsScreen(
        state.delivery ?: return, if (state.categories.isEmpty()) state.accounts.map { it.copy(sorting = false) } else state.accounts, allowed, unrestricted, state.onlyPrimary,
        onlyPriority = state.onlyPriority.takeIf { state.priority.ready && state.accounts.any { it.priority } },
        onBack = { model.showNotifications(false) },
        onChoose = {
            model.choose(it)
            if (it == Delivery.Instant && !unrestricted) unrestrict()
        },
        onAllow = {
            context.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName))
        },
        onUnrestrict = ::unrestrict,
        onOnlyPrimary = model::notifyOnlyPrimary, onOnlyPriority = model::notifyOnlyPriority,
        onAccount = {
            context.startActivity(
                Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
                    .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
                    .putExtra(Settings.EXTRA_CHANNEL_ID, Notifier.channel(it.id)),
            )
        },
    )
}

@Composable
private fun Home(state: UiState, model: MailViewModel, places: Places) {
    val drawer = rememberDrawerState(DrawerValue.Closed)
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var unfolded by remember { mutableStateOf(OpenFolders.read(context)) }
    BackHandler(drawer.isOpen) { scope.launch { drawer.close() } }
    ModalNavigationDrawer(
        drawerState = drawer,
        gesturesEnabled = drawer.isOpen, // swipes on the list archive and mark as read
        scrimColor = Color.Black.copy(alpha = .5f),
        drawerContent = {
            Drawer(
                state.counts[null] ?: 0, state.drafts.size, state.accounts, state.folders,
                onInbox = { scope.launch { drawer.close() }; model.showTab(null) },
                onDrafts = { scope.launch { drawer.close() }; model.showDrafts(true) },
                onFolder = { scope.launch { drawer.close() }; model.showFolder(it) },
                onSettings = { scope.launch { drawer.close() }; model.showSettings(true) },
                onAdd = { scope.launch { drawer.close() }; model.startAdding() },
                unfolded = unfolded, snoozedCount = state.snoozed.size, onSnoozed = { scope.launch { drawer.close() }; model.showSnoozed(true) },
                onUnfold = { unfolded = if (it in unfolded) unfolded - it else unfolded + it; OpenFolders.save(context, unfolded) },
            )
        },
    ) {
        InboxScreen(
            state,
            onMenu = { scope.launch { drawer.open() } },
            onTab = model::showTab, onRefresh = model::refresh, onMore = model::loadMoreSeen,
            onOpen = model::open, onSwipe = model::swipe, onAllSeen = model::markAllSeen, onGroup = model::showGroup,
            onCompose = model::compose, onDrafts = { model.showDrafts(true) }, onAccount = model::editAccount, onToggle = model::toggleTab,
            onOther = model::showOther, onPeek = model::peek, onSearch = model::showSearch,
            onTimes = model::seenTimes, onNeed = model::loadSeen, onTop = model::seenAtTop,
            list = places.at("inbox", "${state.tabs.sorted()} ${state.halves != null && state.other}"),
        )
    }
}

@Composable
fun Drawer(
    newCount: Int, draftCount: Int, accounts: List<Account>, folders: List<OwnFolder>,
    onInbox: () -> Unit, onDrafts: () -> Unit, onFolder: (Folder) -> Unit, onSettings: () -> Unit, onAdd: () -> Unit,
    /** See [OpenFolders]. */
    unfolded: Set<String> = emptySet(), onUnfold: (String) -> Unit = {},
    snoozedCount: Int = 0, onSnoozed: () -> Unit = {},
) {
    val palette = LocalPalette.current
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
            // Without any, there is nothing to see there.
            if (snoozedCount > 0) DrawerRow(Modifier.clickable(onClick = onSnoozed)) {
                Glyph(Icons.Clock, null)
                Text(stringResource(R.string.snoozed), Modifier.weight(1f))
                Text("$snoozedCount", color = palette.faint)
            }
            DrawerRow(Modifier.clickable(onClick = onDrafts)) {
                Glyph(Icons.Draft, null)
                Text(stringResource(R.string.drafts), Modifier.weight(1f))
                if (draftCount > 0) Text("$draftCount", color = palette.faint)
            }
            listOf(Folder.Sent, Folder.Archive, Folder.Trash, Folder.Spam).forEach {
                DrawerRow(Modifier.clickable { onFolder(it) }) {
                    Glyph(it.icon, null)
                    Text(it.title(folders), Modifier.weight(1f))
                }
            }
            val withFolders = accounts.filter { account -> folders.any { it.account == account.id } }
            if (withFolders.isNotEmpty()) HorizontalDivider(Modifier.padding(horizontal = 10.dp, vertical = 6.dp), color = palette.line)
            withFolders.forEach { account ->
                val key = OpenFolders.key(account.id)
                val open = key in unfolded
                val state = stringResource(if (open) R.string.unfolded else R.string.folded)
                DrawerRow(Modifier.clickable(role = Role.Button) { onUnfold(key) }.semantics { heading(); stateDescription = state }, end = 16.dp) {
                    // With one account there is nothing to tell apart.
                    val title = if (accounts.size > 1) account.name else stringResource(R.string.folders)
                    Text(title, Modifier.weight(1f), palette.faint, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Glyph(Icons.Down, null, Modifier.size(16.dp).rotate(if (open) 180f else 0f), palette.faint)
                }
                if (open) OpenFolders.visible(folders.filter { it.account == account.id }, unfolded).forEach { (folder, hasMore) ->
                    val inside = OpenFolders.key(folder)
                    DrawerRow(Modifier.clickable { onFolder(folder.folder) }, end = if (hasMore) 0.dp else 10.dp) {
                        FolderName(folder)
                        if (hasMore) {
                            val isOpen = inside in unfolded
                            Box(Modifier.size(48.dp).clip(RoundedCornerShape(8.dp)).clickable(role = Role.Button) { onUnfold(inside) }, Alignment.Center) {
                                Glyph(Icons.Down, stringResource(if (isOpen) R.string.fold else R.string.unfold, folder.name), Modifier.size(16.dp).rotate(if (isOpen) 180f else 0f), palette.faint)
                            }
                        }
                    }
                }
            }
        }
        DrawerRow(Modifier.clickable(onClick = onSettings)) {
            Glyph(Icons.Settings, null)
            Text(stringResource(R.string.settings))
        }
        DrawerRow(Modifier.clickable(onClick = onAdd)) {
            Glyph(Icons.Plus, null)
            Text(stringResource(R.string.add_account))
        }
    }
}

@Composable
private fun DrawerRow(modifier: Modifier = Modifier, end: Dp = 10.dp, content: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit) =
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).then(modifier).heightIn(min = 48.dp).padding(start = 10.dp, end = end),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically, content = content,
    )

/** The colored mark that says which account something belongs to. */
@Composable
fun AccountBar(color: Color, modifier: Modifier = Modifier) =
    Spacer(modifier.width(4.dp).clip(RoundedCornerShape(2.dp)).background(color))

@Composable
fun ToastBar(toast: Toast, onUndo: () -> Unit, onGone: () -> Unit, modifier: Modifier = Modifier) {
    val palette = LocalPalette.current
    LaunchedEffect(toast) {
        delay(6_000)
        onGone()
    }
    Row(
        modifier.navigationBarsPadding().padding(horizontal = Rim, vertical = 12.dp).widthIn(max = 480.dp).fillMaxWidth().clip(RoundedCornerShape(16.dp))
            .background(palette.ink).padding(start = 16.dp, end = 6.dp).semantics { liveRegion = LiveRegionMode.Polite },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val text = when (toast) {
            is Toast.Moved -> if (toast.conversations > 1) pluralStringResource(R.plurals.archived_many, toast.conversations, toast.conversations) else stringResource(
                when (toast.how) {
                    Move.Archived -> R.string.archived
                    Move.Deleted -> R.string.deleted
                    Move.Spam -> R.string.marked_spam
                    Move.NotSpam -> R.string.marked_not_spam
                    Move.Filed -> R.string.moved_to
                },
                toast.to,
            )
            is Toast.Read -> stringResource(R.string.marked_read)
            is Toast.Sending -> stringResource(R.string.sending_from, toast.account)
            is Toast.Scheduled -> stringResource(R.string.sends_at, dueTime(LocalContext.current, toast.at))
            is Toast.Snoozed -> stringResource(R.string.snoozed_until, dueTime(LocalContext.current, toast.until))
            is Toast.Sorted -> stringResource(if (toast.priority) R.string.moved_to_priority else R.string.moved_to_other)
            is Toast.AlreadySent -> stringResource(R.string.already_sent)
            is Toast.Note -> stringResource(toast.text)
        }
        Text(text, Modifier.weight(1f).padding(vertical = 14.dp), color = palette.background)
        if (toast !is Toast.AlreadySent && toast !is Toast.Note) TextButton(onUndo) { Text(stringResource(R.string.undo), color = palette.background, fontWeight = FontWeight.Bold) }
    }
}

@Composable
fun IconButton(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, onClick: () -> Unit) =
    Box(Modifier.size(48.dp).clip(RoundedCornerShape(8.dp)).clickable(onClick = onClick), Alignment.Center) { Glyph(icon, label) }

/** At the top left. What is drawn of the icon begins at [edge], in line with what is below, and not the larger space that can be touched. */
@Composable
fun FirstButton(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, edge: Dp = Edge, onClick: () -> Unit) {
    val drawn = when (icon) {
        Icons.Back -> 20.dp
        Icons.Close -> 18.5.dp
        else -> 16.5.dp
    }
    Box(Modifier.width(48.dp + edge - drawn).wrapContentWidth(Alignment.End, unbounded = true)) { IconButton(icon, label, onClick) }
}
