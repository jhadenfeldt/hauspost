package dev.hadenfeldt.hauspost.ui

import android.net.Uri
import android.text.format.Formatter
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.hadenfeldt.hauspost.Composing
import dev.hadenfeldt.hauspost.Formatted
import dev.hadenfeldt.hauspost.linkAddress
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
import uniffi.hauspost.Span
import uniffi.hauspost.Style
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
    // All of it is the sheet that is written on.
    Column(Modifier.fillMaxSize().background(palette.raised).systemBarsPadding().imePadding()) {
        Row(Modifier.padding(top = 8.dp, end = 20.dp, bottom = 6.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
            FirstButton(Icons.Close, stringResource(R.string.close_keep), 20.dp, onClose)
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
        var body by remember { mutableStateOf(TextFieldValue(draft.body, TextRange(draft.beforeSignature(accounts)))) }
        // Another sender can bring another signature.
        if (body.text != draft.body) body = TextFieldValue(draft.body, TextRange(body.selection.start.coerceAtMost(draft.body.length)))
        var writing by remember { mutableStateOf(false) }
        // Chosen for what is written next, until the cursor moves.
        var next by remember { mutableStateOf(emptyMap<Style, Boolean>()) }
        var linking by remember { mutableStateOf(false) }
        val now = Formatted(body.text, draft.styles, body.selection)
        fun change(to: Formatted, composition: TextRange? = null) {
            body = TextFieldValue(to.text, to.selection, composition)
            next = emptyMap()
            if (to.text != now.text || to.styles != now.styles) write { it.copy(body = to.text, styles = to.styles) }
        }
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
            BasicTextField(
                body,
                {
                    if (it.text != body.text) {
                        val to = now.typed(it.text, it.selection, next)
                        change(to, it.composition.takeIf { _ -> to.text == it.text })
                    } else {
                        if (it.selection != body.selection) next = emptyMap()
                        body = it
                    }
                },
                Modifier.fillMaxWidth().heightIn(min = 200.dp).padding(horizontal = 20.dp, vertical = 18.dp)
                    .focusRequester(bodyFocus).onFocusChanged { writing = it.isFocused }.semantics { contentDescription = label },
                textStyle = LocalTextStyle.current.copy(color = palette.ink, fontSize = 16.sp, lineHeight = 25.sp),
                cursorBrush = SolidColor(palette.accent),
                keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences),
                visualTransformation = remember(draft.styles, palette.accent) {
                    VisualTransformation { TransformedText(shown(it.text, draft.styles, palette.accent), OffsetMapping.Identity) }
                },
            )
            if (draft.quote.isNotEmpty() || draft.quoteIntro.isNotEmpty()) Quote(draft) { write { it.copy(quoteIntro = "", quote = "") } }
        }
        fun back() {
            linking = false
            bodyFocus.requestFocus()
        }
        if (linking) LinkBar(now, ::back) { change(it); back() }
        else if (writing) FormatBar(now, next, { next = it }, { linking = true }) { change(it) }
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

/** The text as it looks when it arrives. */
private fun shown(text: String, styles: List<Span>, link: Color) = buildAnnotatedString {
    append(text)
    // Both lines have to be said at once.
    val lines = styles.filter { it.style is Style.Underline || it.style is Style.Strike || it.style is Style.Link }
    val cuts = lines.flatMap { listOf(it.start.toInt(), it.end.toInt()) }.filter { it <= text.length }.distinct().sorted()
    cuts.zipWithNext { from, to ->
        val here = lines.filter { it.start.toInt() <= from && it.end.toInt() >= to }.map { it.style }
        addStyle(SpanStyle(textDecoration = TextDecoration.combine(here.map { if (it is Style.Strike) TextDecoration.LineThrough else TextDecoration.Underline }.distinct())), from, to)
    }
    styles.filter { it.end.toInt() <= text.length }.forEach {
        val look = when (it.style) {
            is Style.Bold -> SpanStyle(fontWeight = FontWeight.Bold)
            is Style.Italic -> SpanStyle(fontStyle = FontStyle.Italic)
            is Style.Link -> SpanStyle(link)
            else -> return@forEach
        }
        addStyle(look, it.start.toInt(), it.end.toInt())
    }
}

/** Stands above the keyboard while the message is written. */
@Composable
private fun FormatBar(now: Formatted, next: Map<Style, Boolean>, onNext: (Map<Style, Boolean>) -> Unit, onLink: () -> Unit, onChange: (Formatted) -> Unit) {
    val palette = LocalPalette.current
    @Composable
    fun Choice(icon: ImageVector, label: Int, on: Boolean, onClick: () -> Unit) = Box(
        Modifier.size(48.dp).padding(3.dp).clip(RoundedCornerShape(8.dp)).background(if (on) palette.selected else Color.Transparent)
            .toggleable(on, role = Role.Checkbox) { onClick() },
        Alignment.Center,
    ) { Glyph(icon, stringResource(label), tint = if (on) palette.accent else palette.ink) }
    HorizontalDivider(color = palette.line)
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 2.dp)) {
        for ((style, icon, label) in listOf(Triple(Style.Bold, Icons.Bold, R.string.bold), Triple(Style.Italic, Icons.Italic, R.string.italic), Triple(Style.Underline, Icons.Underline, R.string.underline))) {
            val on = next[style] ?: now.has(style)
            Choice(icon, label, on) { if (now.selection.collapsed) onNext(next + (style to !on)) else onChange(now.style(now.selection, style, !on)) }
        }
        Choice(Icons.Bullets, R.string.bullets, now.inList(false)) { onChange(now.toggleList(false)) }
        Choice(Icons.Numbers, R.string.numbers, now.inList(true)) { onChange(now.toggleList(true)) }
        Choice(Icons.Link, R.string.link, now.link != null, onLink)
    }
}

/** Takes the place of the buttons while an address is typed. */
@Composable
private fun LinkBar(now: Formatted, onClose: () -> Unit, onChange: (Formatted) -> Unit) {
    val palette = LocalPalette.current
    val there = now.link
    val asksWords = there == null && now.selection.collapsed
    var words by rememberSaveable { mutableStateOf("") }
    var address by rememberSaveable { mutableStateOf((there?.style as? Style.Link)?.to.orEmpty()) }
    val whole = linkAddress(address)
    val done = { whole?.let { onChange(now.linkTo(it, words.trim().ifEmpty { address.trim() })) } }
    val first = remember { FocusRequester() }
    LaunchedEffect(Unit) { first.requestFocus() }
    @Composable
    fun Field(label: Int, value: String, modifier: Modifier, options: KeyboardOptions, onDone: () -> Unit, onType: (String) -> Unit) = FieldRow(label) {
        val name = stringResource(label)
        BasicTextField(
            value, onType, modifier.weight(1f).padding(vertical = 13.dp).semantics { contentDescription = name },
            textStyle = LocalTextStyle.current.copy(color = palette.ink), singleLine = true, cursorBrush = SolidColor(palette.accent),
            keyboardOptions = options, keyboardActions = KeyboardActions(onDone = { onDone() }),
        )
    }
    BackHandler(onBack = onClose)
    HorizontalDivider(color = palette.line)
    if (asksWords) Field(R.string.link_words, words, Modifier.focusRequester(first), KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Next), {}) { words = it }
    Field(
        R.string.link_address, address, if (asksWords) Modifier else Modifier.focusRequester(first),
        KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri, imeAction = ImeAction.Done), { done() },
    ) { address = it }
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), Arrangement.End, Alignment.CenterVertically) {
        if (there != null) TextButton({ onChange(now.linkTo(null)) }) { Text(stringResource(R.string.link_remove)) }
        TextButton(onClose) { Text(stringResource(R.string.cancel)) }
        TextButton({ done() }, enabled = whole != null) { Text(stringResource(R.string.link_set)) }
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
                    .background(if (sender == from) palette.selected else Color.Transparent)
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
        if (draft.quoteFormatted) Text(stringResource(R.string.quote_formatted), Modifier.padding(bottom = 10.dp), palette.faint, fontSize = 13.sp)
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
        Row(Modifier.padding(top = 8.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            FirstButton(Icons.Back, stringResource(R.string.back), onClick = onBack)
            Text(stringResource(R.string.drafts), Modifier.semantics { heading() }, fontSize = 22.sp, lineHeight = 28.sp, letterSpacing = (-.4).sp, fontWeight = Strong)
        }
        ListTabs(state, state.drafts.map { it.account }, onTab, onToggle)
        val drafts = state.drafts.filter { state.lists(it.account) }
        if (drafts.isEmpty()) Text(stringResource(R.string.no_drafts), Modifier.padding(Edge), palette.faint)
        LazyColumn {
            items(drafts, key = { it.id }) { draft ->
                Row(
                    Modifier.fillMaxWidth().clickable { if (draft.scheduled != null) scheduled = draft else onOpen(draft.id) }.padding(horizontal = Edge, vertical = 9.dp),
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
