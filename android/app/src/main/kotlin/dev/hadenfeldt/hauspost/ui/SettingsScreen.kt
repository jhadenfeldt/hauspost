package dev.hadenfeldt.hauspost.ui

import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.listSaver
import androidx.activity.compose.BackHandler
import dev.hadenfeldt.hauspost.PriorityState
import androidx.compose.material3.LinearProgressIndicator
import android.text.format.Formatter
import android.content.Intent
import android.provider.Settings
import androidx.core.net.toUri
import androidx.compose.ui.platform.LocalContext
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.hadenfeldt.hauspost.Delivery
import dev.hadenfeldt.hauspost.R
import dev.hadenfeldt.hauspost.Swipe
import dev.hadenfeldt.hauspost.Swipes
import dev.hadenfeldt.hauspost.Theme
import uniffi.hauspost.Account
import uniffi.hauspost.Category

/** The first page: one line for each subject, then the accounts. */
@Composable
fun SettingsScreen(
    delivery: Delivery,
    accounts: List<Account>,
    contacts: Boolean,
    /** Android does not allow it. */
    contactsRefused: Boolean,
    onBack: () -> Unit,
    onInbox: () -> Unit,
    onNotifications: () -> Unit,
    onContacts: (Boolean) -> Unit,
    onAccount: (Account) -> Unit,
    onLog: () -> Unit,
    theme: Theme = Theme.Graphite,
    onAppearance: () -> Unit = {},
) = Column(Modifier.fillMaxSize().systemBarsPadding()) {
    TopBar(R.string.settings, onBack)
    Column(Modifier.verticalScroll(rememberScrollState())) {
        SettingRow(stringResource(R.string.inbox), stringResource(R.string.inbox_settings_text), Icons.Inbox, onClick = onInbox)
        SettingRow(stringResource(R.string.appearance), stringResource(theme.title), Icons.Look, onClick = onAppearance)
        val how = when (delivery) {
            Delivery.Instant -> R.string.instantly
            Delivery.Regular -> R.string.regularly
            Delivery.Off -> R.string.never
        }
        SettingRow(stringResource(R.string.notifications), stringResource(how), Icons.Bell, onClick = onNotifications)
        Row(Modifier.padding(horizontal = Edge), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
            Glyph(Icons.Person, null)
            SwitchRow(stringResource(R.string.contacts), stringResource(R.string.contacts_text), contacts, onContacts)
        }
        if (contactsRefused) {
            val context = LocalContext.current
            SettingRow(stringResource(R.string.contacts_refused), stringResource(R.string.open_android_settings), Icons.Warning) {
                context.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, "package:${context.packageName}".toUri()))
            }
        }
        SettingRow(stringResource(R.string.log), stringResource(R.string.log_text), Icons.Draft, onClick = onLog)
        Heading(R.string.accounts)
        accounts.forEach { account -> SettingRow(account.name, account.username, account = account) { onAccount(account) } }
    }
}

/** What the inbox does with mail. */
@Composable
fun InboxSettingsScreen(
    swipes: Swipes,
    /** The groups that are kept apart from Primary. */
    categories: List<Category>,
    priority: PriorityState,
    onBack: () -> Unit,
    onSwipes: (Swipes) -> Unit,
    onCategory: (Category, Boolean) -> Unit,
    onDownload: () -> Unit,
    onRemove: () -> Unit,
) = Column(Modifier.fillMaxSize().systemBarsPadding()) {
    /** The side being chosen: true for right. */
    var choosing by remember { mutableStateOf<Boolean?>(null) }
    TopBar(R.string.inbox, onBack)
    Column(Modifier.verticalScroll(rememberScrollState())) {
        Heading(R.string.swipes)
        SettingRow(stringResource(R.string.swipe_right), stringResource(swipes.right.title)) { choosing = true }
        SettingRow(stringResource(R.string.swipe_left), stringResource(swipes.left.title)) { choosing = false }
        Heading(R.string.categories)
        Column(Modifier.padding(horizontal = Edge)) {
            for ((category, title, text) in listOf(
                Triple(Category.UPDATES, R.string.updates, R.string.updates_text), Triple(Category.PROMOTIONS, R.string.promotions, R.string.promotions_text),
            )) SwitchRow(stringResource(title), stringResource(text), category in categories) { onCategory(category, it) }
            Text(stringResource(R.string.categories_text), Modifier.padding(top = 4.dp), color = LocalPalette.current.faint)
        }
        Heading(R.string.priority)
        Column(Modifier.padding(horizontal = Edge), Arrangement.spacedBy(12.dp)) { PrioritySettings(priority, onDownload, onRemove) }
    }
    choosing?.let { right ->
        val title = stringResource(if (right) R.string.swipe_right else R.string.swipe_left)
        val choices = Swipe.entries.map { it to stringResource(it.title) }
        ChooseOne(title, null, choices, if (right) swipes.right else swipes.left, onClose = { choosing = null }) {
            choosing = null
            onSwipes(if (right) swipes.copy(right = it) else swipes.copy(left = it))
        }
    }
}

@Composable
private fun PrioritySettings(priority: PriorityState, onDownload: () -> Unit, onRemove: () -> Unit) {
    val palette = LocalPalette.current
    val context = LocalContext.current
    val size = Formatter.formatShortFileSize(context, priority.size)
    Text(stringResource(if (priority.ready) R.string.priority_on else R.string.priority_about), color = palette.faint)
    priority.error?.let { ErrorLine(it.words) }
    when {
        priority.downloading -> {
            LinearProgressIndicator({ priority.downloaded.toFloat() / priority.size.coerceAtLeast(1) }, Modifier.fillMaxWidth())
            Text(stringResource(R.string.priority_downloading, Formatter.formatShortFileSize(context, priority.downloaded), size), Modifier.padding(bottom = 24.dp), palette.faint)
        }
        !priority.ready -> Button(onDownload, Modifier.padding(bottom = 24.dp).fillMaxWidth().heightIn(min = 48.dp), shape = RoundedCornerShape(8.dp)) {
            Text(stringResource(R.string.priority_download, size), fontWeight = FontWeight.SemiBold)
        }
        else -> {
            var removing by remember { mutableStateOf(false) }
            TextButton({ removing = true }, Modifier.padding(bottom = 24.dp).fillMaxWidth()) { Text(stringResource(R.string.priority_remove), color = palette.danger) }
            if (removing) AlertDialog(
                onDismissRequest = { removing = false },
                title = { Text(stringResource(R.string.priority_remove_title)) },
                text = { Text(stringResource(R.string.priority_remove_text)) },
                confirmButton = { TextButton({ removing = false; onRemove() }) { Text(stringResource(R.string.remove)) } },
                dismissButton = { TextButton({ removing = false }) { Text(stringResource(R.string.cancel)) } },
            )
        }
    }
}

/** A dialog to choose one of several values. A tap chooses and closes it. */
@Composable
internal fun <T> ChooseOne(title: String, text: String?, choices: List<Pair<T, String>>, chosen: T, onClose: () -> Unit, onChoose: (T) -> Unit) = AlertDialog(
    onDismissRequest = onClose,
    title = { Text(title) },
    text = {
        Column(Modifier.selectableGroup().verticalScroll(rememberScrollState())) {
            text?.let { Text(it, Modifier.padding(bottom = 8.dp)) }
            choices.forEach { (value, label) ->
                Row(
                    Modifier.fillMaxWidth().selectable(value == chosen, role = Role.RadioButton) { onChoose(value) }.heightIn(min = 48.dp),
                    horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically,
                ) {
                    RadioButton(value == chosen, null)
                    Text(label, color = LocalPalette.current.ink)
                }
            }
        }
    },
    confirmButton = { TextButton(onClose) { Text(stringResource(R.string.cancel)) } },
)

private val Swipe.title
    get() = when (this) {
        Swipe.Archive -> R.string.archive
        Swipe.Delete -> R.string.delete
        Swipe.Read -> R.string.read_or_unread
        Swipe.Snooze -> R.string.snooze
        Swipe.Spam -> R.string.mark_spam
        Swipe.None -> R.string.nothing
    }

/** How one account appears in the app. */
@Composable
fun AccountScreen(
    account: Account, onBack: () -> Unit, onSave: (Account) -> Unit, onRemove: () -> Unit, canSort: Boolean = true, hasPriority: Boolean = false,
    /** The name that the server puts on mail. Null when this account cannot send. */
    sentAs: String? = null,
    refused: Boolean = false, onSignIn: () -> Unit = {},
) {
    // What is stored can change meanwhile, so only what the user sees here is kept.
    val saver = listSaver<Account, Any>({ listOf(it.name, it.color.toInt(), it.inUnified, it.sorting, it.priority, it.senderName, it.signature) }) { kept ->
        val (name, color, inUnified, sorting, priority) = kept
        account.copy(
            name = name as String, color = (color as Int).toUByte(), inUnified = inUnified as Boolean, sorting = sorting as Boolean, priority = priority as Boolean,
            senderName = kept[5] as String, signature = kept[6] as String,
        )
    }
    var edited by rememberSaveable(account.id, stateSaver = saver) { mutableStateOf(account) }
    var removing by remember { mutableStateOf(false) }
    val save = { if (edited.name.isNotBlank()) onSave(edited.copy(name = edited.name.trim())) }
    // Like everywhere in the settings, changes stay. An empty name is no name.
    val leave = { if (edited == account) onBack() else onSave(edited.copy(name = edited.name.trim().ifEmpty { account.name })) }
    BackHandler(onBack = leave)
    Column(Modifier.fillMaxSize().systemBarsPadding().imePadding()) {
        TopBar(R.string.account, leave)
        Column(
            Modifier.widthIn(max = 520.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = Edge, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(18.dp),
        ) {
            Text(account.username, color = LocalPalette.current.faint)
            if (refused) {
                ErrorLine(stringResource(R.string.refused_text))
                Button(onSignIn, Modifier.fillMaxWidth().heightIn(min = 48.dp), shape = RoundedCornerShape(8.dp)) { Text(stringResource(R.string.sign_in_again), fontWeight = FontWeight.SemiBold) }
            }
            Field(R.string.name, edited.name, { edited = edited.copy(name = it) }, KeyboardOptions(imeAction = ImeAction.Done))
            ColorChoice(edited.color.toInt()) { edited = edited.copy(color = it.toUByte()) }
            SwitchRow(stringResource(R.string.show_in_all), stringResource(R.string.show_in_all_text), edited.inUnified) { edited = edited.copy(inUnified = it) }
            if (canSort) SwitchRow(stringResource(R.string.sort_inbox), stringResource(R.string.sort_inbox_text), edited.sorting) { edited = edited.copy(sorting = it) }
            if (hasPriority) SwitchRow(stringResource(R.string.account_priority), stringResource(R.string.account_priority_text), edited.priority) { edited = edited.copy(priority = it) }
            if (sentAs != null) {
                Text(stringResource(R.string.writing), Modifier.padding(top = 6.dp).semantics { heading() }, LocalPalette.current.faint, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                Field(
                    R.string.sender_name, edited.senderName, { edited = edited.copy(senderName = it) },
                    KeyboardOptions(KeyboardCapitalization.Words, imeAction = ImeAction.Next), hint = sentAs.ifEmpty { null }, note = stringResource(R.string.sender_name_text),
                )
                Field(
                    R.string.signature, edited.signature, { edited = edited.copy(signature = it) },
                    KeyboardOptions(KeyboardCapitalization.Sentences), note = stringResource(R.string.signature_text), lines = 3,
                )
            }
            Button(save, Modifier.fillMaxWidth().heightIn(min = 48.dp), enabled = edited.name.isNotBlank(), shape = RoundedCornerShape(8.dp)) {
                Text(stringResource(R.string.save), fontWeight = FontWeight.SemiBold)
            }
            TextButton({ removing = true }, Modifier.fillMaxWidth()) { Text(stringResource(R.string.remove_account), color = LocalPalette.current.danger) }
        }
    }
    if (removing) {
        AlertDialog(
            onDismissRequest = { removing = false },
            title = { Text(stringResource(R.string.remove_title, account.name)) },
            text = { Text(stringResource(R.string.remove_text)) },
            confirmButton = { TextButton({ removing = false; onRemove() }) { Text(stringResource(R.string.remove)) } },
            dismissButton = { TextButton({ removing = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}

@Composable
internal fun TopBar(title: Int, onBack: () -> Unit) =
    Row(Modifier.padding(top = 8.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        FirstButton(Icons.Back, stringResource(R.string.back), onClick = onBack)
        Text(stringResource(title), Modifier.semantics { heading() }, fontSize = 22.sp, lineHeight = 28.sp, letterSpacing = (-.4).sp, fontWeight = Strong)
    }

@Composable
internal fun Heading(text: Int) = Text(
    stringResource(text), Modifier.padding(start = Edge, top = 22.dp, bottom = 6.dp).semantics { heading() },
    color = LocalPalette.current.faint, fontSize = 13.sp, fontWeight = FontWeight.SemiBold,
)

@Composable
private fun SettingRow(title: String, value: String, icon: ImageVector? = null, account: Account? = null, onClick: () -> Unit) = Row(
    Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).heightIn(min = 60.dp).padding(horizontal = Edge, vertical = 8.dp),
    horizontalArrangement = Arrangement.spacedBy(if (icon == null) 12.dp else 16.dp), verticalAlignment = Alignment.CenterVertically,
) {
    icon?.let { Glyph(it, null) }
    account?.let { AccountBar(LocalPalette.current.account(it.color.toInt()), Modifier.height(32.dp)) }
    Column(Modifier.weight(1f)) {
        Text(title, fontWeight = FontWeight.SemiBold)
        Text(value, color = LocalPalette.current.faint, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
