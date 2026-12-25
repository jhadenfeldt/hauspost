package dev.hadenfeldt.hauspost.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.net.toUri
import dev.hadenfeldt.hauspost.AccountColor
import dev.hadenfeldt.hauspost.AddAccount
import dev.hadenfeldt.hauspost.R
import uniffi.hauspost.MailException

@Composable
fun AddAccountScreen(
    form: AddAccount,
    canClose: Boolean,
    edit: ((AddAccount) -> AddAccount) -> Unit,
    onNext: () -> Unit,
    onBack: () -> Unit,
    onClose: () -> Unit,
    onImport: () -> Unit,
    onSkip: () -> Unit,
) = Column(Modifier.fillMaxSize().systemBarsPadding().imePadding(), horizontalAlignment = Alignment.CenterHorizontally) {
    val palette = LocalPalette.current
    Row(Modifier.fillMaxWidth().padding(horizontal = 6.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(48.dp)) { if (form.step == 0 || form.step == 2) IconButton(Icons.Back, stringResource(R.string.back), onBack) }
        Box(Modifier.weight(1f), Alignment.Center) {
            val place = when {
                form.step == 0 -> ""
                form.importing -> stringResource(R.string.import_position, form.position + 1, form.imported.size)
                else -> stringResource(R.string.step, form.step)
            }
            Text(place, color = palette.faint)
        }
        Box(Modifier.size(48.dp)) { if (canClose) IconButton(Icons.Close, stringResource(R.string.close), onClose) }
    }
    Column(
        Modifier.widthIn(max = 520.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 22.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp),
    ) {
        when (form.step) {
            0 -> ChooseImported(form, edit)
            1 -> FindServer(form, edit, onNext)
            2 -> SignInForm(form, edit, onNext)
            else -> Choose(form, edit)
        }
        (form.fileError?.let { stringResource(it) } ?: form.error?.let { errorText(it, form) })?.let {
            Text(it, Modifier.semantics { liveRegion = LiveRegionMode.Assertive })
        }
        val complete = when (form.step) {
            0 -> form.imported.any { it.selected }
            1 -> if (form.server.isNullOrBlank()) form.address.substringAfter('@', "").isNotBlank() else true
            2 -> form.username.isNotBlank() && form.password.isNotEmpty()
            else -> true
        }
        Button(onNext, Modifier.fillMaxWidth().heightIn(min = 48.dp), enabled = complete && !form.busy, shape = RoundedCornerShape(8.dp)) {
            if (form.busy) {
                CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            } else {
                Text(stringResource(listOf(R.string.continue_button, R.string.continue_button, R.string.sign_in, R.string.done)[form.step]), fontWeight = FontWeight.SemiBold)
            }
        }
        if (form.step == 1 && form.server == null) {
            TextButton({ edit { it.copy(server = "") } }, Modifier.fillMaxWidth()) { Text(stringResource(R.string.enter_server)) }
        }
        if (form.step == 1 && !form.importing) {
            TextButton(onImport, Modifier.fillMaxWidth(), enabled = !form.busy) { Text(stringResource(R.string.import_button)) }
        }
        if (form.step > 0 && form.importing) {
            TextButton(onSkip, Modifier.fillMaxWidth()) { Text(stringResource(R.string.skip_account)) }
        }
    }
}

@Composable
private fun Title(title: Int, text: Int) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    Text(stringResource(title), Modifier.semantics { heading() }, fontSize = 24.sp, lineHeight = 30.sp, fontWeight = Strong)
    Text(stringResource(text), color = LocalPalette.current.faint)
}

@Composable
internal fun Field(
    label: Int, value: String, onChange: (String) -> Unit, keyboard: KeyboardOptions, onNext: () -> Unit = {},
    hint: String? = null, hidden: Boolean = false, trailing: (@Composable () -> Unit)? = null,
) = OutlinedTextField(
    value, onChange, Modifier.fillMaxWidth(), label = { Text(stringResource(label)) }, singleLine = true,
    placeholder = hint?.let { { Text(it) } }, trailingIcon = trailing, shape = RoundedCornerShape(8.dp),
    visualTransformation = if (hidden) PasswordVisualTransformation() else VisualTransformation.None,
    keyboardOptions = keyboard, keyboardActions = KeyboardActions(onGo = { onNext() }),
)

@Composable
private fun ChooseImported(form: AddAccount, edit: ((AddAccount) -> AddAccount) -> Unit) {
    Title(R.string.import_title, R.string.import_text)
    Column {
        form.imported.forEachIndexed { i, account ->
            val text = if (account.known) stringResource(R.string.import_known) else account.address
            SwitchRow(account.name, text, account.selected) { on ->
                edit { it.copy(imported = it.imported.mapIndexed { j, other -> if (i == j) other.copy(selected = on) else other }) }
            }
        }
    }
}

@Composable
private fun FindServer(form: AddAccount, edit: ((AddAccount) -> AddAccount) -> Unit, onNext: () -> Unit) {
    if (form.importing) Title(R.string.import_looking_title, R.string.import_looking_text) else Title(R.string.add_title, R.string.add_text)
    val server = form.server
    Field(
        R.string.email_address, form.address, { text -> edit { it.copy(address = text) } },
        KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Email, imeAction = if (server == null) ImeAction.Go else ImeAction.Next), onNext,
    )
    if (server != null) {
        Field(
            R.string.server, server, { text -> edit { it.copy(server = text) } },
            KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go), onNext, stringResource(R.string.server_hint),
        )
    }
}

private const val APP_PASSWORDS = "https://myaccount.google.com/apppasswords"

@Composable
private fun SignInForm(form: AddAccount, edit: ((AddAccount) -> AddAccount) -> Unit, onNext: () -> Unit) {
    val palette = LocalPalette.current
    if (form.isGmail) Title(R.string.google_title, R.string.google_text) else Title(R.string.server_found, R.string.password_text)
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(palette.button).padding(16.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        val url = form.foundServer.toUri()
        Glyph(Icons.Check, null, tint = palette.accent)
        Column {
            Text(if (form.isGmail) form.address.trim() else url.host.orEmpty(), fontWeight = FontWeight.SemiBold)
            if (url.scheme !in listOf("http", "imap")) Text(stringResource(R.string.secure_connection), color = palette.faint)
            // JMAP uses the same server for everything.
            if (url.scheme.orEmpty().startsWith("imap") && !form.isGmail) {
                val sending = url.getQueryParameter("smtp")?.toUri()?.host
                Text(if (sending != null) stringResource(R.string.sends_with, sending) else stringResource(R.string.cannot_send), color = palette.faint)
            }
        }
    }
    if (form.isGmail) {
        val browser = LocalUriHandler.current
        var failed by remember { mutableStateOf(false) }
        OutlinedButton(
            // Without a browser, this fails.
            { failed = runCatching { browser.openUri(APP_PASSWORDS) }.isFailure },
            Modifier.fillMaxWidth().heightIn(min = 48.dp), shape = RoundedCornerShape(8.dp),
        ) { Text(stringResource(R.string.google_create), fontWeight = FontWeight.SemiBold) }
        if (failed) Text(stringResource(R.string.google_no_browser, APP_PASSWORDS))
    } else {
        Field(
            R.string.username, form.username, { text -> edit { it.copy(username = text) } },
            KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Email, imeAction = ImeAction.Next),
        )
    }
    var visible by remember { mutableStateOf(false) }
    Field(
        if (form.isGmail) R.string.app_password else R.string.password, form.password, { text -> edit { it.copy(password = text) } },
        KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = ImeAction.Go), onNext, hidden = !visible,
        trailing = { TextButton({ visible = !visible }) { Text(stringResource(if (visible) R.string.hide_password else R.string.show_password)) } },
    )
}

@Composable
private fun Choose(form: AddAccount, edit: ((AddAccount) -> AddAccount) -> Unit) {
    Title(R.string.signed_in, R.string.choose_text)
    Field(R.string.name, form.name, { text -> edit { it.copy(name = text) } }, KeyboardOptions(imeAction = ImeAction.Done))
    ColorChoice(form.color) { color -> edit { it.copy(color = color) } }
    Column {
        SwitchRow(stringResource(R.string.show_in_all), stringResource(R.string.show_in_all_text), form.inAll) { on -> edit { it.copy(inAll = on) } }
        form.found.filter { !it.personal }.forEach { shared ->
            SwitchRow(stringResource(R.string.add_shared, shared.name), stringResource(R.string.add_shared_text), shared.remoteId in form.shared) { on ->
                edit { it.copy(shared = if (on) it.shared + shared.remoteId else it.shared - shared.remoteId) }
            }
        }
    }
}

@Composable
internal fun ColorChoice(chosen: Int, onChoose: (Int) -> Unit) {
    val palette = LocalPalette.current
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(stringResource(R.string.color), fontWeight = FontWeight.SemiBold)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalArrangement = Arrangement.spacedBy(4.dp), maxItemsInEachRow = 6) {
            AccountColor.entries.forEachIndexed { i, color ->
                val name = stringResource(color.label)
                Box(
                    Modifier.size(48.dp).clip(RoundedCornerShape(8.dp)).background(if (chosen == i) palette.selected else palette.background)
                        .selectable(chosen == i, role = Role.RadioButton) { onChoose(i) }.semantics { contentDescription = name },
                    Alignment.Center,
                ) { Box(Modifier.size(24.dp).clip(RoundedCornerShape(6.dp)).background(palette.account(i))) }
            }
        }
    }
}

@Composable
internal fun SwitchRow(title: String, text: String, on: Boolean, onChange: (Boolean) -> Unit) = Row(
    Modifier.fillMaxWidth().toggleable(on, role = Role.Switch, onValueChange = onChange).heightIn(min = 60.dp).padding(vertical = 6.dp),
    horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically,
) {
    Column(Modifier.weight(1f)) {
        Text(title, fontWeight = FontWeight.SemiBold)
        Text(text, color = LocalPalette.current.faint)
    }
    Switch(on, null)
}

@Composable
private fun errorText(error: MailException, form: AddAccount) = when (error) {
    is MailException.ServerNotFound -> stringResource(
        when {
            form.importing -> R.string.error_import_server
            form.server.isNullOrBlank() -> R.string.error_no_server
            else -> R.string.error_no_server_typed
        },
    )
    is MailException.AuthFailed -> stringResource(if (form.isGmail) R.string.error_auth_google else R.string.error_auth)
    is MailException.Insecure -> stringResource(R.string.error_insecure)
    is MailException.Offline -> stringResource(R.string.error_offline)
    else -> stringResource(R.string.error_other, error.message.orEmpty())
}
