package dev.hadenfeldt.hauspost.ui

import uniffi.hauspost.Attachment
import dev.hadenfeldt.hauspost.Files
import dev.hadenfeldt.hauspost.FileState
import dev.hadenfeldt.hauspost.FileKey
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.compose.rememberLauncherForActivityResult
import android.text.format.Formatter
import android.net.Uri
import androidx.compose.ui.draw.alpha
import androidx.compose.runtime.key
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Box
import androidx.core.net.toUri
import android.content.Intent
import android.content.Context
import android.content.ActivityNotFoundException
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.hadenfeldt.hauspost.OpenConversation
import dev.hadenfeldt.hauspost.R
import dev.hadenfeldt.hauspost.Unsubscribing
import uniffi.hauspost.Account
import uniffi.hauspost.Answer
import uniffi.hauspost.Category
import uniffi.hauspost.Folder
import uniffi.hauspost.Message
import uniffi.hauspost.OwnFolder
import uniffi.hauspost.Sorting
import uniffi.hauspost.Unsubscribe

@Composable
fun ConversationScreen(
    open: OpenConversation, account: Account, onBack: () -> Unit,
    /** Null when no account can send. */
    onReply: ((all: Boolean) -> Unit)?,
    onSpam: () -> Unit, onNotSpam: () -> Unit, onArchive: () -> Unit, onDelete: () -> Unit,
    /** Where to put mail from this sender. Null leaves it to the app. */
    onSort: (Category?) -> Unit,
    /** The groups that are kept apart from Primary. */
    categories: List<Category> = listOf(Category.UPDATES, Category.PROMOTIONS),
    /** Puts it in Priority, or in Other. */
    onPriority: (Boolean) -> Unit = {},
    /** Opens a file that came with this message, the one at this place in its list. */
    onFile: (message: String, index: Int, Attachment) -> Unit = { _, _, _ -> },
    onSaveFile: (message: String, index: Int, Attachment, to: Uri) -> Unit = { _, _, _, _ -> },
    /** Asks the sender of a message to send no more. */
    onUnsubscribe: (message: String) -> Unit = {},
    onForward: () -> Unit = {},
    folders: List<OwnFolder> = emptyList(),
    onMove: (Folder, name: String) -> Unit = { _, _ -> },
    /** Always shows pictures from this address, or no longer. */
    onImages: (String, Boolean) -> Unit = { _, _ -> },
    /** Takes it out of the inbox for some time, or changes that. */
    onSnooze: () -> Unit = {},
    /** Answers the invitation in a message. */
    onAnswer: (message: String, Answer) -> Unit = { _, _ -> },
) {
    val targets = open.targets(folders)
    var moving by rememberSaveable { mutableStateOf(false) }
    if (moving) MoveDialog(targets, onClose = { moving = false }) { to, name ->
        moving = false
        onMove(to, name)
    }
    val opening = LocalOpening.current
    val palette = LocalPalette.current
    Column(Modifier.fillMaxSize().pageGround(opening, palette).systemBarsPadding()) {
        Row(Modifier.padding(top = 4.dp, end = 3.dp).onPage(opening)) {
            FirstButton(Icons.Back, stringResource(R.string.back), onClick = onBack)
            Spacer(Modifier.weight(1f))
            if (!open.setAside) {
                if (open.messages.isEmpty() || open.messages.any { !isMine(it, account) }) IconButton(Icons.Spam, stringResource(R.string.mark_spam), onSpam)
                if (open.inInbox) {
                    IconButton(Icons.Clock, stringResource(R.string.snooze), onSnooze)
                    IconButton(Icons.Archive, stringResource(R.string.archive), onArchive)
                }
            }
            if (!open.spam && targets.isNotEmpty()) IconButton(Icons.Folder, stringResource(R.string.move_to)) { moving = true }
            if (open.from != Folder.Trash) IconButton(Icons.Delete, stringResource(R.string.delete), onDelete)
        }
        if (open.spam || !open.setAside && open.messages.any { it.possibleSpam }) SpamNotice(open.spam, onNotSpam)
        open.snoozedUntil?.takeIf { open.inInbox && !open.setAside }?.let { SnoozedLine(it, onSnooze) }
        Column(
            Modifier.weight(1f).padding(horizontal = Rim).padding(top = 2.dp).growingSheet(opening, palette).onPage(opening, moves = true).clip(RoundedCornerShape(SheetCorner))
                .verticalScroll(rememberScrollState()).padding(start = Edge - Rim, end = Edge - Rim, top = 18.dp, bottom = 24.dp),
        ) {
            Text(
                open.subject.ifEmpty { stringResource(R.string.no_subject) }, Modifier.padding(bottom = if (open.sorting == null && open.priority == null) 8.dp else 0.dp).semantics { heading() },
                fontSize = 25.sp, lineHeight = 31.sp, letterSpacing = (-.5).sp, fontWeight = Strongest,
            )
            if (open.sorting != null || open.priority != null) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(20.dp)) {
                    open.sorting?.let { SortingLine(it, categories, onSort) }
                    open.priority?.let { MoveLine(it) { onPriority(!it) } }
                }
            }
            if (open.messages.isEmpty() && !open.loading) Text(stringResource(R.string.mail_gone), color = LocalPalette.current.faint)
            // By message, so that what was chosen for one, such as showing its pictures, never moves to another.
            open.messages.forEachIndexed { i, message -> key(message.id) {
                if (i > 0) HorizontalDivider(color = palette.line)
                val last = i == open.messages.lastIndex
                var expanded by rememberSaveable { mutableStateOf(false) }
                // It stays open when an answer comes in below.
                if (last && !open.loading) LaunchedEffect(Unit) { expanded = true }
                val leaving = open.unsubscribing[message.id]
                val unsubscribe: (@Composable () -> Unit)? = message.unsubscribe?.takeIf { leaving == null || leaving == Unsubscribing.Failed }?.let {
                    { UnsubscribeButton(it, knownName(message.sender, message.address, false), leaving != null) { onUnsubscribe(message.id) } }
                }
                if (last || expanded) MessageView(message, account, open.loading, open.spam, { onImages(message.address, it) }, unsubscribe) {
                    if (message.unsubscribe != null) UnsubscribeState(leaving)
                    message.invitation?.let { InvitationCard(it, sender(message, account, open.spam), isMine(message, account), open.answering[message.id]) { answer -> onAnswer(message.id, answer) } }
                    if (message.files().isNotEmpty()) FileList(message, open.files, onFile, onSaveFile)
                } else Collapsed(message, account, open.spam) { expanded = true }
            } }
        }
        if (onReply != null && open.messages.isNotEmpty()) ReplyBar(open.messages.last().toOthers, open.messages.last().loaded, onReply, onForward)
    }
}

@Composable
private fun SnoozedLine(until: Long, onChange: () -> Unit) = Row(
    Modifier.onPage(LocalOpening.current).padding(horizontal = Rim, vertical = 4.dp).fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(LocalPalette.current.button).clickable(role = Role.Button, onClick = onChange).heightIn(min = 48.dp).padding(horizontal = Edge - Rim),
    Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
) {
    Glyph(Icons.Clock, null)
    Text(stringResource(R.string.snoozed_until, dueTime(LocalContext.current, until)), Modifier.weight(1f))
    Text(stringResource(R.string.change), color = LocalPalette.current.accent, fontWeight = FontWeight.SemiBold)
}

internal val ReplyBarHeight = 68.dp

/** At the bottom, where the thumb is. The text is needed first: it says whom to answer, and what to quote. */
@Composable
private fun ReplyBar(toOthers: Boolean, ready: Boolean, onReply: (all: Boolean) -> Unit, onForward: () -> Unit) {
    Row(Modifier.fillMaxWidth().onPage(LocalOpening.current, moves = true).padding(horizontal = Rim, vertical = 8.dp), Arrangement.spacedBy(4.dp)) {
        BarButton(Icons.Reply, R.string.reply, Modifier.weight(1f), ready, main = true) { onReply(false) }
        if (toOthers) BarButton(Icons.ReplyAll, R.string.reply_all, Modifier.weight(1f), ready) { onReply(true) }
        // Next to two others there is only room for its icon.
        BarButton(Icons.PassOn, R.string.forward, if (toOthers) Modifier.width(56.dp) else Modifier.weight(1f), ready, short = toOthers, onClick = onForward)
    }
}

/** The [main] one is filled, so that it is found without reading. */
@Composable
private fun BarButton(icon: ImageVector, text: Int, modifier: Modifier, enabled: Boolean, short: Boolean = false, main: Boolean = false, onClick: () -> Unit) {
    val palette = LocalPalette.current
    val color = if (main) palette.onAccent else palette.soft
    Row(
        modifier.alpha(if (enabled) 1f else .4f).clip(RoundedCornerShape(17.dp)).then(if (main) Modifier.background(palette.accent) else Modifier).clickable(enabled, role = Role.Button, onClick = onClick)
            .heightIn(min = 52.dp).padding(horizontal = 8.dp),
        Arrangement.spacedBy(9.dp, Alignment.CenterHorizontally), Alignment.CenterVertically,
    ) {
        Glyph(icon, if (short) stringResource(text) else null, Modifier.size(22.dp), color)
        if (!short) Text(stringResource(text), color = color, fontWeight = if (main) Strongest else FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** Shows the group of the conversation, and changes it for the sender. */
@Composable
private fun SortingLine(sorting: Sorting, categories: List<Category>, onSort: (Category?) -> Unit) {
    var choosing by remember { mutableStateOf(false) }
    val faint = LocalPalette.current.faint
    Row(
        Modifier.clickable(onClickLabel = stringResource(R.string.change), role = Role.Button) { choosing = true }.heightIn(min = 48.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(stringResource(sorting.category.title), color = faint)
        Glyph(Icons.Down, null, Modifier.size(16.dp), faint)
    }
    if (choosing) {
        val choices = (listOf(Category.PRIMARY) + categories).map { it to stringResource(it.title) } + (null to stringResource(R.string.sort_automatically))
        ChooseOne(stringResource(R.string.always_put_in), sorting.sender, choices, sorting.rule, onClose = { choosing = false }) {
            choosing = false
            onSort(it)
        }
    }
}

@Composable
private fun MoveLine(priority: Boolean, onMove: () -> Unit) = Row(
    Modifier.clickable(role = Role.Button, onClick = onMove).heightIn(min = 48.dp),
    horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically,
) {
    val faint = LocalPalette.current.faint
    Glyph(Icons.Move, null, Modifier.size(16.dp), faint)
    Text(stringResource(if (priority) R.string.move_to_other else R.string.move_to_priority), color = faint)
}

/** Says what became of it. */
@Composable
private fun UnsubscribeState(state: Unsubscribing?) = Box(Modifier.semantics { liveRegion = LiveRegionMode.Polite }) {
    val line = when (state) {
        null -> return@Box
        Unsubscribing.Asking -> R.string.unsubscribe_asking
        Unsubscribing.Asked -> R.string.unsubscribe_asked
        Unsubscribing.Failed -> R.string.unsubscribe_failed
    }
    Text(stringResource(line), Modifier.padding(bottom = 14.dp), LocalPalette.current.faint)
}

/** Offers to get no more of this mail, or to try again. */
@Composable
private fun UnsubscribeButton(way: Unsubscribe, sender: String, failed: Boolean, onUnsubscribe: () -> Unit) {
    val context = LocalContext.current
    var asking by remember { mutableStateOf(false) }
    val page = when (way) {
        is Unsubscribe.Ask -> way.page
        is Unsubscribe.Page -> way.page
    }
    when {
        !failed -> MailButton(R.string.unsubscribe) { asking = true }
        page != null -> MailButton(R.string.open_page) { browse(context, page) }
        else -> MailButton(R.string.try_again, onUnsubscribe)
    }
    if (asking) {
        val (text, button) = when (way) {
            is Unsubscribe.Ask -> stringResource(if (way.page == null) R.string.unsubscribe_by_mail else R.string.unsubscribe_by_request, way.to) to R.string.unsubscribe
            is Unsubscribe.Page -> stringResource(R.string.unsubscribe_on_page, way.to) to R.string.open_page
        }
        AlertDialog(
            onDismissRequest = { asking = false },
            title = { Text(stringResource(R.string.unsubscribe_title, sender)) },
            text = { Text(text) },
            confirmButton = {
                TextButton({
                    asking = false
                    if (way is Unsubscribe.Page) browse(context, way.page) else onUnsubscribe()
                }) { Text(stringResource(button)) }
            },
            dismissButton = { TextButton({ asking = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}

/** One of the small buttons above a mail. Looks lower than the space that can be touched. */
@Composable
private fun MailButton(text: Int, onClick: () -> Unit) = Box(
    Modifier.clip(RoundedCornerShape(8.dp)).clickable(role = Role.Button, onClick = onClick).heightIn(min = 48.dp).padding(vertical = 6.dp)
        .clip(RoundedCornerShape(8.dp)).background(LocalPalette.current.button).heightIn(min = 36.dp).padding(horizontal = 14.dp),
    Alignment.Center,
) { Text(stringResource(text), fontWeight = FontWeight.Medium) }

/** What is seldom needed for a mail. */
@Composable
private fun MoreMenu(choices: List<Pair<Int, () -> Unit>>) {
    var shown by remember { mutableStateOf(false) }
    // Takes less room than can be touched, and its dots end where the mail does.
    Box(Modifier.size(20.dp, 40.dp), Alignment.Center) {
        Box(Modifier.requiredSize(48.dp).offset(x = 7.dp)) {
            IconButton(Icons.More, stringResource(R.string.more)) { shown = true }
            DropdownMenu(shown, { shown = false }, containerColor = LocalPalette.current.button) {
                choices.forEach { (text, choose) -> DropdownMenuItem({ Text(stringResource(text)) }, { shown = false; choose() }) }
            }
        }
    }
}

@Composable
internal fun LineButton(text: Int, onClick: () -> Unit) = Box(Modifier.clickable(role = Role.Button, onClick = onClick).heightIn(min = 48.dp), Alignment.CenterStart) {
    Text(stringResource(text), color = LocalPalette.current.accent, fontWeight = FontWeight.SemiBold)
}

private fun browse(context: Context, page: String) {
    try {
        context.startActivity(Intent(Intent.ACTION_VIEW, page.toUri()))
    } catch (_: ActivityNotFoundException) {
        // No browser.
    }
}

/** Says so in words, because a color alone is easy to miss. */
@Composable
private fun SpamNotice(isSpam: Boolean, onNotSpam: () -> Unit) {
    val palette = LocalPalette.current
    Row(
        Modifier.onPage(LocalOpening.current).padding(horizontal = Rim, vertical = 4.dp).fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(palette.button).heightIn(min = 52.dp).padding(start = Edge - Rim),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        Glyph(Icons.Spam, null)
        Text(stringResource(if (isSpam) R.string.is_spam_text else R.string.possible_spam_text), Modifier.weight(1f).padding(vertical = 8.dp))
        TextButton(onNotSpam) { Text(stringResource(R.string.not_spam), color = palette.accent, fontWeight = FontWeight.SemiBold) }
    }
}

/** The user name helps until the first sync has fetched the account's addresses. */
private fun isMine(message: Message, account: Account) = message.mine || message.address.equals(account.username, ignoreCase = true)

@Composable
private fun sender(message: Message, account: Account, spam: Boolean) =
    if (isMine(message, account)) stringResource(R.string.you) else knownName(message.sender, message.address, message.possibleSpam || spam)

@Composable
private fun Collapsed(message: Message, account: Account, spam: Boolean, onOpen: () -> Unit) = Row(
    Modifier.fillMaxWidth().clickable(onClick = onOpen).heightIn(min = 48.dp),
    horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically,
) {
    val faint = LocalPalette.current.faint
    Text(sender(message, account, spam), color = LocalPalette.current.soft, fontWeight = FontWeight.SemiBold, maxLines = 1)
    Text(message.preview, Modifier.weight(1f), faint, maxLines = 1, overflow = TextOverflow.Ellipsis)
    if (message.hasAttachment) Clip()
    Text(shortTime(LocalContext.current, message.receivedAt), color = faint, fontSize = 12.sp, maxLines = 1)
}

@Composable
internal fun MessageView(
    message: Message, account: Account, loading: Boolean, spam: Boolean,
    /** Null when it cannot be chosen to always show the pictures of this sender. */
    onImages: ((Boolean) -> Unit)? = null,
    /** A button for it, if there is anything to press. */
    unsubscribe: (@Composable () -> Unit)? = null, belowSender: @Composable () -> Unit = {},
) = Column(Modifier.padding(vertical = 14.dp)) {
    val palette = LocalPalette.current
    val text = message.text
    val html = message.html?.takeIf { message.loaded && (text == null || isDesigned(it)) }
    val pictures = remember(html) { html != null && hasRemote(html) }
    val always = message.showImages
    val onAlways = onImages.takeIf { pictures && !spam && !message.possibleSpam }
    var once by rememberSaveable { mutableStateOf(false) }
    var dark by rememberSaveable { mutableStateOf(false) }
    // The address too, because anyone can choose a name that looks right.
    val details = when {
        isMine(message, account) -> message.recipients.takeIf { it.isNotEmpty() }?.let { stringResource(R.string.to_people, it) }
        message.address == message.sender -> stringResource(R.string.to_people, account.name)
        else -> stringResource(R.string.address_to, message.address, account.name)
    }
    Row(Modifier.height(IntrinsicSize.Min).padding(bottom = 14.dp), Arrangement.spacedBy(12.dp)) {
        AccountBar(palette.account(account.color.toInt()), Modifier.fillMaxHeight().padding(vertical = 3.dp))
        if (!isMine(message, account)) Picture(knownName(message.sender, message.address, message.possibleSpam || spam), message.address, 40.dp, message.possibleSpam || spam)
        Column(Modifier.weight(1f)) {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(sender(message, account, spam), Modifier.weight(1f), fontSize = 16.sp, fontWeight = Strongest, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (message.hasAttachment) Clip()
                Text(longTime(LocalContext.current, message.receivedAt), color = palette.faint, fontSize = 12.sp, maxLines = 1)
            }
            // Wraps, so that the end of a long address, its domain, is never cut off.
            if (details != null) Text(details, color = palette.faint, fontSize = 13.5.sp, lineHeight = 19.sp, maxLines = 8, overflow = TextOverflow.Ellipsis)
        }
        val choices = listOfNotNull(
            onAlways?.let { (if (always) R.string.images_not_always else R.string.images_always_long) to { once = false; it(!always) } },
            if (html != null && palette.dark) (if (dark) R.string.lighten else R.string.darken) to { dark = !dark } else null,
        )
        if (choices.isNotEmpty()) MoreMenu(choices)
    }
    belowSender()
    // Once the pictures are there, it is clear whether they are wanted every time.
    val offer = pictures && !always && (!once || onAlways != null)
    if (offer || unsubscribe != null) FlowRow(Modifier.padding(bottom = 8.dp), Arrangement.spacedBy(8.dp)) {
        if (offer) if (once) MailButton(R.string.images_always) { once = false; onAlways?.invoke(true) } else MailButton(R.string.show_images) { once = true }
        unsubscribe?.invoke()
    }
    when {
        !message.loaded -> Text(stringResource(if (loading) R.string.loading_message else R.string.message_unavailable), color = palette.faint)
        html != null -> HtmlBody(html, once || always, dark)
        else -> SelectionContainer {
            Text(withLinks(text.orEmpty().replace("\r", "").trim(), palette.accent), fontSize = 16.5.sp, lineHeight = 26.sp)
        }
    }
}

/** With their places. A calendar file says nothing that the card for it does not. */
private fun Message.files() = attachments.withIndex().filter { (_, file) -> invitation == null || !(file.kind.equals("text/calendar", true) || file.name.endsWith(".ics", true)) }

/** The files of a message, above its text, where they are not missed in a long one. */
@Composable
private fun FileList(
    message: Message, states: Map<FileKey, FileState>,
    onOpen: (String, Int, Attachment) -> Unit, onSave: (String, Int, Attachment, Uri) -> Unit,
) = Column(Modifier.padding(bottom = 14.dp), Arrangement.spacedBy(6.dp)) {
    val palette = LocalPalette.current
    val files = message.files()
    var all by rememberSaveable(message.id) { mutableStateOf(files.size <= 4) }
    files.take(if (all) files.size else 3).forEach { (index, file) ->
        val state = states[FileKey(message.id, index)]
        val save = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument(Files.kind(file))) { to -> if (to != null) onSave(message.id, index, file, to) }
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).background(palette.button).clickable(onClickLabel = stringResource(R.string.open), role = Role.Button) { onOpen(message.id, index, file) }
                .heightIn(min = 56.dp).padding(start = 14.dp),
            Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
        ) {
            Glyph(Icons.Clip, null, Modifier.size(18.dp), palette.faint)
            Column(Modifier.weight(1f).padding(vertical = 8.dp).semantics { liveRegion = LiveRegionMode.Polite }) {
                // The end says what kind of file it is, so it always shows.
                Text(file.name, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                val size = Formatter.formatShortFileSize(LocalContext.current, file.size.toLong())
                Text(
                    when (state) {
                        FileState.Loading -> stringResource(R.string.file_loading)
                        FileState.Failed -> stringResource(R.string.file_failed)
                        null -> file.name.substringAfterLast('.', "").uppercase().let { if (it.isEmpty()) size else stringResource(R.string.file_details, it, size) }
                    },
                    color = if (state == FileState.Failed) palette.danger else palette.faint, fontSize = 13.sp,
                )
            }
            IconButton(Icons.Save, stringResource(R.string.file_save, file.name)) { runCatching { save.launch(file.name) } }
        }
    }
    if (!all) LineButton(R.string.file_all) { all = true }
}

private val DESIGNED = Regex("<(table|img|style)\\b|background", RegexOption.IGNORE_CASE)

/** Mail that relies on its layout. Anything simpler reads better as plain text in the app's own style. */
fun isDesigned(html: String) = DESIGNED.containsMatchIn(html)

private val LINK = Regex("https?://[^\\s<>\"]+[^\\s<>\".,;:!?)\\]']", RegexOption.IGNORE_CASE)

fun withLinks(text: String, color: Color): AnnotatedString = buildAnnotatedString {
    append(text)
    val style = TextLinkStyles(SpanStyle(color = color, textDecoration = TextDecoration.Underline))
    LINK.findAll(text).forEach { addLink(LinkAnnotation.Url(it.value, style), it.range.first, it.range.last + 1) }
}
