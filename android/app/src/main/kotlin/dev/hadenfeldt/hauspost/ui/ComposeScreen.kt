package dev.hadenfeldt.hauspost.ui

import android.net.Uri
import android.text.format.Formatter
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.hadenfeldt.hauspost.Composing
import dev.hadenfeldt.hauspost.MailViewModel
import dev.hadenfeldt.hauspost.R
import dev.hadenfeldt.hauspost.namesOnly
import dev.hadenfeldt.hauspost.UiState
import dev.hadenfeldt.hauspost.bareAddress
import uniffi.hauspost.Account
import uniffi.hauspost.Draft
import uniffi.hauspost.DraftFile
import uniffi.hauspost.MailException
import dev.hadenfeldt.hauspost.beforeSignature
import dev.hadenfeldt.hauspost.sentBy
import uniffi.hauspost.Sender
import uniffi.hauspost.mostSent

@Composable
fun ComposeScreen(
    composing: Composing,
    accounts: List<Account>,
    senders: List<Sender>,
    write: ((Draft) -> Draft) -> Unit,
    lookUp: (String) -> Unit,
    onClose: () -> Unit,
    onDiscard: () -> Unit,
    onSend: () -> Unit,
    /** To use the contacts. Null once the user has decided. */
    onContacts: (() -> Unit)? = null,
    /** Files are still being added. */
    attaching: Boolean = false,
    onAttach: (List<Uri>) -> Unit = {},
    onDetach: (Long) -> Unit = {},
    /** Sends it at a time, in milliseconds since 1970. */
    onSendAt: (Long) -> Unit = {},
) {
    val palette = LocalPalette.current
    val draft = composing.draft
    var asking by remember { mutableStateOf(false) }
    var choosingTime by rememberSaveable { mutableStateOf(false) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents(), onAttach)
    val busy = composing.sending || attaching
    Column(Modifier.fillMaxSize().systemBarsPadding().imePadding()) {
        Row(Modifier.padding(start = 6.dp, top = 8.dp, end = 12.dp, bottom = 6.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
            IconButton(Icons.Close, stringResource(R.string.close_keep), onClose)
            Text(if (composing.saved) stringResource(R.string.draft_saved) else "", Modifier.weight(1f), palette.faint, maxLines = 1)
            IconButton(Icons.Clip, stringResource(R.string.attach)) { runCatching { pick.launch("*/*") } }
            IconButton(Icons.Delete, stringResource(R.string.discard_draft)) { if (composing.untouched) onDiscard() else asking = true }
            IconButton(Icons.Clock, stringResource(R.string.send_later)) { if (!busy) choosingTime = true }
            Box(
                Modifier.clip(RoundedCornerShape(8.dp)).background(if (busy) palette.button else palette.accent)
                    .clickable(!busy, role = Role.Button, onClick = onSend).heightIn(min = 48.dp).padding(horizontal = 18.dp),
                Alignment.Center,
            ) { Text(stringResource(R.string.send), color = if (busy) palette.faint else palette.onAccent, fontWeight = FontWeight.SemiBold) }
        }
        val most = Formatter.formatShortFileSize(LocalContext.current, mostSent().toLong())
        listOfNotNull(
            composing.error?.let { errorText(it) },
            composing.tooLarge.takeIf { it.isNotEmpty() }?.let { stringResource(R.string.error_too_large, it.joinToString(), most) },
            composing.unreadable.takeIf { it.isNotEmpty() }?.let { stringResource(R.string.error_unreadable, it.joinToString()) },
        ).forEach {
            ErrorLine(it, Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 10.dp).semantics { liveRegion = LiveRegionMode.Polite }, maxLines = 4)
        }
        if (draft.formatted) Text(stringResource(R.string.draft_formatted), Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 10.dp), palette.faint, fontSize = 13.sp)
        val toFocus = remember { FocusRequester() }
        val bodyFocus = remember { FocusRequester() }
        LaunchedEffect(draft.id) { (if (draft.to.isEmpty()) toFocus else bodyFocus).requestFocus() }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
            FromRow(draft, accounts, senders, write)
            var more by rememberSaveable(draft.id) { mutableStateOf(draft.cc.isNotEmpty() || draft.bcc.isNotEmpty()) }
            Addresses(R.string.to, draft.to, composing.people, lookUp, onContacts, Modifier.focusRequester(toFocus), trailing = {
                if (!more) IconButton(Icons.Down, stringResource(R.string.more_recipients)) { more = true }
            }) { text -> write { it.copy(to = text) } }
            if (more) {
                Addresses(R.string.cc, draft.cc, composing.people, lookUp, onContacts) { text -> write { it.copy(cc = text) } }
                Addresses(R.string.bcc, draft.bcc, composing.people, lookUp, onContacts) { text -> write { it.copy(bcc = text) } }
            }
            FieldRow(R.string.subject) {
                val label = stringResource(R.string.subject)
                BasicTextField(
                    draft.subject, { text -> write { it.copy(subject = text) } },
                    Modifier.weight(1f).padding(vertical = 13.dp).semantics { contentDescription = label },
                    textStyle = LocalTextStyle.current.copy(color = palette.ink), singleLine = true, cursorBrush = SolidColor(palette.accent),
                    keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Next),
                )
            }
            if (draft.files.isNotEmpty() || attaching) AttachedFiles(draft.files, attaching, onDetach)
            val label = stringResource(R.string.message)
            var body by remember { mutableStateOf(TextFieldValue(draft.body, TextRange(draft.beforeSignature(accounts)))) }
            // Another sender can bring another signature.
            if (body.text != draft.body) body = TextFieldValue(draft.body, TextRange(body.selection.start.coerceAtMost(draft.body.length)))
            BasicTextField(
                body,
                {
                    val changed = it.text != body.text
                    body = it
                    if (changed) write { d -> d.copy(body = it.text) }
                },
                Modifier.fillMaxWidth().heightIn(min = 200.dp).padding(horizontal = 20.dp, vertical = 18.dp)
                    .focusRequester(bodyFocus).semantics { contentDescription = label },
                textStyle = LocalTextStyle.current.copy(color = palette.ink, fontSize = 16.sp, lineHeight = 25.sp),
                cursorBrush = SolidColor(palette.accent),
                keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences),
            )
            if (draft.quote.isNotEmpty() || draft.quoteIntro.isNotEmpty()) Quote(draft) { write { it.copy(quoteIntro = "", quote = "") } }
        }
    }
    if (choosingTime) WhenDialog(R.string.send_later, { choosingTime = false }) {
        choosingTime = false
        onSendAt(it)
    }
    if (asking) {
        AlertDialog(
            onDismissRequest = { asking = false },
            title = { Text(stringResource(R.string.discard_title)) },
            text = if (draft.onServer) ({ Text(stringResource(R.string.discard_everywhere)) }) else null,
            confirmButton = { TextButton({ asking = false; onDiscard() }) { Text(stringResource(R.string.discard)) } },
            dismissButton = { TextButton({ asking = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}

@Composable
private fun errorText(error: MailException) = when (error) {
    is MailException.BadAddress -> stringResource(R.string.error_address, error.detail)
    is MailException.NoRecipient -> stringResource(R.string.error_recipient)
    else -> stringResource(R.string.error_other, error.words)
}

@Composable
private fun FieldRow(label: Int, modifier: Modifier = Modifier, content: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit) {
    Row(modifier.fillMaxWidth().heightIn(min = 48.dp).padding(start = 20.dp, end = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Text(stringResource(label), Modifier.widthIn(min = 56.dp), LocalPalette.current.faint)
        content()
    }
    HorizontalDivider(color = LocalPalette.current.line)
}

@Composable
private fun FromRow(draft: Draft, accounts: List<Account>, senders: List<Sender>, write: ((Draft) -> Draft) -> Unit) {
    val palette = LocalPalette.current
    var open by remember { mutableStateOf(false) }
    @Composable
    fun Who(sender: Sender, modifier: Modifier) {
        val account = accounts.firstOrNull { it.id == sender.account } ?: return
        AccountBar(palette.account(account.color.toInt()), Modifier.height(20.dp))
        Row(modifier, Arrangement.spacedBy(6.dp)) {
            Text(account.name, fontWeight = FontWeight.SemiBold, maxLines = 1)
            Text(sender.email, color = palette.faint, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
    val from = senders.firstOrNull { it.account == draft.account && it.identity == draft.identity }
    FieldRow(R.string.from, if (senders.size > 1) Modifier.clickable { open = !open } else Modifier) {
        if (from != null) Who(from, Modifier.weight(1f))
        if (senders.size > 1) Glyph(Icons.Down, null, Modifier.padding(end = 14.dp), palette.faint)
    }
    if (open) {
        senders.forEach { sender ->
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 10.dp).clip(RoundedCornerShape(8.dp))
                    .background(if (sender == from) palette.selected else palette.background)
                    .clickable { open = false; write { it.sentBy(sender, accounts) } }
                    .heightIn(min = 48.dp).padding(horizontal = 10.dp),
                Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
            ) { Who(sender, Modifier.weight(1f)) }
        }
        HorizontalDivider(color = palette.line)
    }
}

/** What stands after the last comma is being typed. */
fun lastAddress(field: String) = field.substringAfterLast(',').trim()

fun completeAddress(field: String, person: String): String {
    val before = field.substringBeforeLast(',', "").trim()
    return (if (before.isEmpty()) "" else "$before, ") + "$person, "
}

@Composable
private fun Addresses(
    label: Int, value: String, people: List<String>, lookUp: (String) -> Unit, onContacts: (() -> Unit)?, modifier: Modifier = Modifier,
    trailing: @Composable () -> Unit = {}, onChange: (String) -> Unit,
) {
    val palette = LocalPalette.current
    var focused by remember { mutableStateOf(false) }
    // Keeps the cursor behind an address that was filled in.
    var field by remember { mutableStateOf(TextFieldValue(value, TextRange(value.length))) }
    if (field.text != value) field = TextFieldValue(value, TextRange(value.length))
    val name = stringResource(label)
    FieldRow(label) {
        BasicTextField(
            field,
            {
                val changed = it.text != field.text
                field = it
                if (changed) {
                    onChange(it.text)
                    lookUp(lastAddress(it.text))
                }
            },
            modifier.weight(1f).padding(vertical = 13.dp).semantics { contentDescription = name }
                .onFocusChanged { if (it.isFocused != focused) { focused = it.isFocused; lookUp("") } },
            textStyle = LocalTextStyle.current.copy(color = palette.ink), cursorBrush = SolidColor(palette.accent),
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Email, imeAction = ImeAction.Next),
            maxLines = 4,
        )
        trailing()
    }
    if (focused && people.isNotEmpty()) {
        people.forEach { person ->
            Row(
                Modifier.fillMaxWidth().clickable { onChange(completeAddress(value, person)); lookUp("") }
                    .heightIn(min = 48.dp).padding(start = if (LocalContacts.current == null) 88.dp else 44.dp, end = 20.dp),
                Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
            ) {
                Picture(person, bareAddress(person), 32.dp)
                Text(person, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        HorizontalDivider(color = palette.line)
    }
    if (focused && onContacts != null) {
        Row(
            Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onContacts).heightIn(min = 48.dp).padding(start = 88.dp, end = 20.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) { Text(stringResource(R.string.suggest_contacts), color = palette.accent, fontWeight = FontWeight.SemiBold) }
        HorizontalDivider(color = palette.line)
    }
}

@Composable
private fun AttachedFiles(files: List<DraftFile>, attaching: Boolean, onDetach: (Long) -> Unit) {
    val palette = LocalPalette.current
    Column(Modifier.padding(start = 20.dp, end = 20.dp, top = 14.dp), Arrangement.spacedBy(6.dp)) {
        files.forEach { file ->
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).background(palette.button).heightIn(min = 48.dp).padding(start = 14.dp),
                Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
            ) {
                Glyph(Icons.Clip, null, Modifier.size(18.dp), palette.faint)
                Text(file.name, Modifier.weight(1f), fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                Text(Formatter.formatShortFileSize(LocalContext.current, file.size.toLong()), color = palette.faint, fontSize = 13.sp, maxLines = 1)
                IconButton(Icons.Close, stringResource(R.string.detach, file.name)) { onDetach(file.id) }
            }
        }
        if (attaching) Text(stringResource(R.string.attaching), Modifier.padding(vertical = 8.dp).semantics { liveRegion = LiveRegionMode.Polite }, palette.faint)
    }
}

@Composable
private fun Quote(draft: Draft, onRemove: () -> Unit) {
    val palette = LocalPalette.current
    var whole by rememberSaveable(draft.id) { mutableStateOf(false) }
    Column(Modifier.padding(start = 20.dp, end = 20.dp, bottom = 24.dp)) {
        HorizontalDivider(color = palette.line)
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(draft.quoteIntro, Modifier.weight(1f).padding(vertical = 14.dp), palette.faint)
            IconButton(Icons.Close, stringResource(R.string.remove_quote), onRemove)
        }
        Text(
            draft.quote, Modifier.fillMaxWidth().clickable { whole = !whole }, palette.faint,
            maxLines = if (whole) Int.MAX_VALUE else 6, overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
fun DraftsScreen(
    state: UiState, onBack: () -> Unit, onOpen: (Long) -> Unit,
    /** Changes when a message goes out that waits for its time. Null sends it now. */
    onReschedule: (Draft, at: Long?) -> Unit = { _, _ -> },
    onTab: (Long?) -> Unit = {}, onToggle: (Long) -> Unit = {},
) {
    var scheduled by remember { mutableStateOf<Draft?>(null) }
    scheduled?.let { draft ->
        val close = { scheduled = null }
        ScheduledDialog(draft, draft.scheduled ?: return@let close(), close, onEdit = { close(); onOpen(draft.id) }) { close(); onReschedule(draft, it) }
    }
    val palette = LocalPalette.current
    val accounts = state.accounts.associateBy { it.id }
    Column(Modifier.fillMaxSize().systemBarsPadding()) {
        Row(Modifier.padding(start = 6.dp, top = 8.dp, end = 6.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(Icons.Back, stringResource(R.string.back), onBack)
            Text(stringResource(R.string.drafts), Modifier.semantics { heading() }, fontSize = 20.sp, fontWeight = Strong)
        }
        ListTabs(state, state.drafts.map { it.account }, onTab, onToggle)
        val drafts = state.drafts.filter { state.lists(it.account) }
        if (drafts.isEmpty()) Text(stringResource(R.string.no_drafts), Modifier.padding(16.dp), palette.faint)
        LazyColumn {
            items(drafts, key = { it.id }) { draft ->
                Row(
                    Modifier.fillMaxWidth().clickable { if (draft.scheduled != null) scheduled = draft else onOpen(draft.id) }.padding(horizontal = 16.dp, vertical = 9.dp),
                    Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
                ) {
                    AccountBar(palette.account(accounts[draft.account]?.color?.toInt() ?: 0), Modifier.height(48.dp))
                    Column(Modifier.weight(1f)) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            val to = listOf(draft.to, draft.cc, draft.bcc).firstOrNull { it.isNotBlank() }
                            OneLine(to?.let(::namesOnly) ?: stringResource(R.string.no_recipient), Modifier.weight(1f), strong = true)
                            val account = accounts[draft.account]?.name
                            if (accounts.size > 1 && state.listTabs.size != 1 && account != null) Text(account, Modifier.widthIn(max = 140.dp), palette.faint, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(shortTime(LocalContext.current, draft.updatedAt), color = palette.faint, fontSize = 12.sp, maxLines = 1)
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            OneLine(draft.subject.ifEmpty { stringResource(R.string.no_subject) }, Modifier.weight(1f))
                            if (draft.files.isNotEmpty()) Glyph(Icons.Clip, stringResource(R.string.has_attachment), Modifier.size(15.dp), palette.faint)
                        }
                        val error = draft.error
                        val due = draft.scheduled
                        when {
                            due != null -> OneLine(stringResource(R.string.sends_at, dueTime(LocalContext.current, due)), color = palette.accent)
                            draft.waiting -> OneLine(stringResource(R.string.waiting_to_send), color = palette.accent)
                            error != null -> ErrorLine(stringResource(R.string.not_sent, error), maxLines = 2)
                            else -> OneLine(draft.body.replace('\n', ' '), color = palette.faint)
                        }
                    }
                }
            }
        }
    }
}

/** When it goes out, for a message that waits for a time the user chose, and not only for a moment or for a connection. */
private val Draft.scheduled get() = sendAt?.takeIf { it > System.currentTimeMillis() + MailViewModel.SEND_DELAY }

@Composable
private fun OneLine(text: String, modifier: Modifier = Modifier, strong: Boolean = false, color: androidx.compose.ui.graphics.Color = LocalPalette.current.ink) =
    Text(text, modifier, color, fontWeight = if (strong) Strong else FontWeight.Normal, maxLines = 1, overflow = TextOverflow.Ellipsis)
