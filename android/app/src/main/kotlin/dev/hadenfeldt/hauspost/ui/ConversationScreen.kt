package dev.hadenfeldt.hauspost.ui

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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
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
import uniffi.hauspost.Account
import uniffi.hauspost.Category
import uniffi.hauspost.Message
import uniffi.hauspost.Sorting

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
) {
    Column(Modifier.fillMaxSize().systemBarsPadding()) {
        Row(Modifier.padding(horizontal = 6.dp, vertical = 8.dp)) {
            IconButton(Icons.Back, stringResource(R.string.back), onBack)
            Spacer(Modifier.weight(1f))
            if (!open.spam) {
                IconButton(Icons.Spam, stringResource(R.string.mark_spam), onSpam)
                IconButton(Icons.Archive, stringResource(R.string.archive), onArchive)
            }
            IconButton(Icons.Delete, stringResource(R.string.delete), onDelete)
        }
        if (open.spam || open.messages.any { it.possibleSpam }) SpamNotice(open.spam, onNotSpam)
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(start = 20.dp, end = 20.dp, top = 14.dp, bottom = 28.dp)) {
            Text(
                open.subject.ifEmpty { stringResource(R.string.no_subject) }, Modifier.padding(bottom = if (open.sorting == null) 18.dp else 0.dp).semantics { heading() },
                fontSize = 22.sp, lineHeight = 28.sp, fontWeight = Strong,
            )
            open.sorting?.let { SortingLine(it, categories, onSort) }
            open.messages.forEachIndexed { i, message ->
                HorizontalDivider(color = LocalPalette.current.line)
                var expanded by rememberSaveable(message.id) { mutableStateOf(false) }
                if (i == open.messages.lastIndex || expanded) MessageView(message, account, open.loading, open.spam) else Collapsed(message, account, open.spam) { expanded = true }
            }
        }
        if (onReply != null && open.messages.isNotEmpty()) ReplyBar(open.messages.last().toOthers, onReply)
    }
}

internal val ReplyBarHeight = 65.dp

/** At the bottom, where the thumb is. */
@Composable
private fun ReplyBar(toOthers: Boolean, onReply: (all: Boolean) -> Unit) {
    HorizontalDivider(color = LocalPalette.current.line)
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), Arrangement.spacedBy(8.dp)) {
        BarButton(Icons.Reply, R.string.reply, Modifier.weight(1f)) { onReply(false) }
        if (toOthers) BarButton(Icons.ReplyAll, R.string.reply_all, Modifier.weight(1f)) { onReply(true) }
    }
}

@Composable
private fun BarButton(icon: ImageVector, text: Int, modifier: Modifier, onClick: () -> Unit) = Row(
    modifier.clip(RoundedCornerShape(8.dp)).background(LocalPalette.current.button).clickable(role = Role.Button, onClick = onClick)
        .heightIn(min = 48.dp).padding(horizontal = 8.dp),
    Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), Alignment.CenterVertically,
) {
    Glyph(icon, null)
    Text(stringResource(text), fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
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

/** Says so in words, because a color alone is easy to miss. */
@Composable
private fun SpamNotice(isSpam: Boolean, onNotSpam: () -> Unit) {
    val palette = LocalPalette.current
    Row(
        Modifier.fillMaxWidth().background(palette.button).heightIn(min = 52.dp).padding(start = 20.dp, end = 8.dp),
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
    Modifier.fillMaxWidth().clickable(onClick = onOpen).heightIn(min = 68.dp),
    horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically,
) {
    val faint = LocalPalette.current.faint
    Text(sender(message, account, spam), fontWeight = FontWeight.SemiBold, maxLines = 1)
    Text(message.preview, Modifier.weight(1f), faint, maxLines = 1, overflow = TextOverflow.Ellipsis)
    Text(shortTime(LocalContext.current, message.receivedAt), color = faint, maxLines = 1)
}

@Composable
private fun MessageView(message: Message, account: Account, loading: Boolean, spam: Boolean) = Column(Modifier.padding(vertical = 12.dp)) {
    val palette = LocalPalette.current
    // The address too, because anyone can choose a name that looks right.
    val details = when {
        isMine(message, account) -> message.recipients.takeIf { it.isNotEmpty() }?.let { stringResource(R.string.to_people, it) }
        message.address == message.sender -> stringResource(R.string.to_people, account.name)
        else -> stringResource(R.string.address_to, message.address, account.name)
    }
    Row(Modifier.height(IntrinsicSize.Min).padding(bottom = 14.dp), Arrangement.spacedBy(12.dp)) {
        AccountBar(palette.account(account.color.toInt()), Modifier.fillMaxHeight())
        if (!isMine(message, account)) Picture(knownName(message.sender, message.address, message.possibleSpam || spam), message.address, 40.dp, message.possibleSpam || spam)
        Column(Modifier.weight(1f)) {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(sender(message, account, spam), Modifier.weight(1f), fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(shortTime(LocalContext.current, message.receivedAt), color = palette.faint)
            }
            // Wraps, so that the end of a long address, its domain, is never cut off.
            if (details != null) Text(details, color = palette.faint, maxLines = 8, overflow = TextOverflow.Ellipsis)
        }
    }
    val text = message.text
    val html = message.html
    when {
        !message.loaded -> Text(stringResource(if (loading) R.string.loading_message else R.string.message_unavailable), color = palette.faint)
        html != null && (text == null || isDesigned(html)) -> HtmlBody(html)
        else -> SelectionContainer {
            Text(withLinks(text.orEmpty().replace("\r", "").trim(), palette.accent), fontSize = 16.sp, lineHeight = 25.sp)
        }
    }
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
