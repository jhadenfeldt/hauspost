package dev.hadenfeldt.hauspost.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.net.toUri
import dev.hadenfeldt.hauspost.AccountColor
import dev.hadenfeldt.hauspost.AddAccount
import dev.hadenfeldt.hauspost.GoogleSignIn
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
    /** The page to sign in on, for the browser. */
    onBrowser: () -> String? = { null },
) = Column(Modifier.fillMaxSize().systemBarsPadding().imePadding(), horizontalAlignment = Alignment.CenterHorizontally) {
    val palette = LocalPalette.current
    Row(Modifier.fillMaxWidth().padding(horizontal = 6.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(48.dp)) { if (form.step == 2) IconButton(Icons.Back, stringResource(R.string.back), onBack) }
        Box(Modifier.weight(1f), Alignment.Center) {
            Text(stringResource(R.string.step, form.step), color = palette.faint)
        }
        Box(Modifier.size(48.dp)) { if (canClose) IconButton(Icons.Close, stringResource(R.string.close), onClose) }
    }
    Column(
        Modifier.widthIn(max = 520.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 22.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp),
    ) {
        val error = form.error?.let { errorText(it, form) }
        // Below the field to change, when it is clear which one that is.
        val atField = form.error is MailException.ServerNotFound || form.error is MailException.AuthFailed
        when (form.step) {
            1 -> FindServer(form, edit, onNext, error.takeIf { atField })
            2 -> if (form.inBrowser) InBrowser(form, error, onBrowser) { edit { it.copy(appPassword = true, error = null) } } else SignInForm(form, edit, onNext, error.takeIf { atField })
            else -> Choose(form, edit)
        }
        if (error != null && (!atField || form.step == 3) && !(form.step == 2 && form.inBrowser)) ErrorLine(error, Modifier.semantics { liveRegion = LiveRegionMode.Assertive })
        val complete = when (form.step) {
            1 -> if (form.server.isNullOrBlank()) form.address.substringAfter('@', "").isNotBlank() else true
            2 -> form.username.isNotBlank() && form.password.isNotEmpty()
            else -> true
        }
        if (form.step != 2 || !form.inBrowser) Button(onNext, Modifier.fillMaxWidth().heightIn(min = 48.dp), enabled = complete && !form.busy, shape = RoundedCornerShape(8.dp)) {
            if (form.busy) {
                CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            } else {
                Text(stringResource(listOf(R.string.continue_button, R.string.sign_in, R.string.done)[form.step - 1]), fontWeight = FontWeight.SemiBold)
            }
        }
        if (form.step == 1 && form.server == null) {
            TextButton({ edit { it.copy(server = "") } }, Modifier.fillMaxWidth()) { Text(stringResource(R.string.enter_server)) }
        }
    }
}

@Composable
private fun Title(title: Int, text: Int) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    Text(stringResource(title), Modifier.semantics { heading() }, fontSize = 24.sp, lineHeight = 30.sp, fontWeight = Strong)
    Text(stringResource(text), color = LocalPalette.current.faint)
}

/** Without the name of the field, which [Throwable.message] has in front. */
internal val MailException.words get() = if (this is MailException.Other) detail else message.orEmpty()

@Composable
internal fun ErrorLine(text: String, modifier: Modifier = Modifier, maxLines: Int = Int.MAX_VALUE) {
    val danger = LocalPalette.current.danger
    Row(modifier, Arrangement.spacedBy(8.dp)) {
        Glyph(Icons.Warning, null, Modifier.padding(top = 2.dp).size(17.dp), danger)
        Text(text, color = danger, fontSize = 15.sp, lineHeight = 21.sp, maxLines = maxLines, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
internal fun Field(
    label: Int, value: String, onChange: (String) -> Unit, keyboard: KeyboardOptions, onNext: () -> Unit = {},
    hint: String? = null, hidden: Boolean = false, error: String? = null, trailing: (@Composable () -> Unit)? = null,
    /** Explains it below. */
    note: String? = null, lines: Int = 1,
) = OutlinedTextField(
    value, onChange, Modifier.fillMaxWidth(), label = { Text(stringResource(label)) }, singleLine = lines == 1, minLines = lines,
    placeholder = hint?.let { { Text(it) } }, trailingIcon = trailing, isError = error != null, shape = RoundedCornerShape(8.dp),
    visualTransformation = if (hidden) PasswordVisualTransformation() else VisualTransformation.None,
    keyboardOptions = keyboard, keyboardActions = KeyboardActions(onGo = { onNext() }),
    supportingText = error?.let { { ErrorLine(it, Modifier.padding(top = 4.dp).semantics { liveRegion = LiveRegionMode.Assertive }) } } ?: note?.let { { Text(it, color = LocalPalette.current.faint) } },
)

@Composable
private fun FindServer(form: AddAccount, edit: ((AddAccount) -> AddAccount) -> Unit, onNext: () -> Unit, error: String?) {
    Title(R.string.add_title, R.string.add_text)
    val server = form.server
    Field(
        R.string.email_address, form.address, { text -> edit { it.copy(address = text) } },
        KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Email, imeAction = if (server == null) ImeAction.Go else ImeAction.Next), onNext,
        error = error.takeIf { server == null },
    )
    if (server != null) {
        Field(
            R.string.server, server, { text -> edit { it.copy(server = text) } },
            KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go), onNext, stringResource(R.string.server_hint), error = error,
        )
    }
}

/** Asks Google in the browser. */
@Composable
private fun InBrowser(form: AddAccount, error: String?, onBrowser: () -> String?, onAppPassword: () -> Unit) {
    val palette = LocalPalette.current
    Title(R.string.google_browser_title, R.string.google_browser_text)
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        Glyph(Icons.Check, null, tint = palette.accent)
        Text(form.address.trim(), fontWeight = FontWeight.SemiBold)
    }
    val context = LocalContext.current
    var failed by remember { mutableStateOf(false) }
    if (error != null) ErrorLine(error, Modifier.semantics { liveRegion = LiveRegionMode.Assertive })
    if (failed) ErrorLine(stringResource(R.string.no_browser_here))
    Button(
        { onBrowser()?.let { page -> failed = runCatching { GoogleSignIn.open(context, page) }.isFailure } },
        Modifier.fillMaxWidth().heightIn(min = 48.dp), enabled = !form.busy, shape = RoundedCornerShape(8.dp),
    ) {
        if (form.busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
        else {
            Text(stringResource(R.string.google_browser_open), fontWeight = FontWeight.SemiBold)
            Glyph(Icons.Browser, null, Modifier.padding(start = 8.dp).size(18.dp))
        }
    }
    Text(stringResource(R.string.google_unverified), color = palette.faint)
    TextButton(onAppPassword, Modifier.fillMaxWidth(), enabled = !form.busy) { Text(stringResource(R.string.use_app_password)) }
}

@Composable
private fun SignInForm(form: AddAccount, edit: ((AddAccount) -> AddAccount) -> Unit, onNext: () -> Unit, error: String?) {
    val palette = LocalPalette.current
    val provider = form.provider
    if (provider != null) Title(provider.title, provider.text) else Title(R.string.server_found, R.string.password_text)
    if (provider != null) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Glyph(Icons.Check, null, tint = palette.accent)
            Text(form.address.trim(), fontWeight = FontWeight.SemiBold)
        }
    } else Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(palette.button).padding(16.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        val url = form.foundServer.toUri()
        Glyph(Icons.Check, null, tint = palette.accent)
        Column {
            Text(url.host.orEmpty(), fontWeight = FontWeight.SemiBold)
            if (url.scheme !in listOf("http", "imap")) Text(stringResource(R.string.secure_connection), color = palette.faint)
            // JMAP uses the same server for everything.
            if (url.scheme.orEmpty().startsWith("imap")) {
                val sending = url.getQueryParameter("smtp")?.toUri()?.host
                Text(if (sending != null) stringResource(R.string.sends_with, sending) else stringResource(R.string.cannot_send), color = palette.faint)
            }
        }
    }
    if (provider != null) {
        val browser = LocalUriHandler.current
        var failed by remember { mutableStateOf(false) }
        // Without a browser, this fails.
        val open = { failed = runCatching { browser.openUri(provider.page) }.isFailure }
        val button = Modifier.fillMaxWidth().heightIn(min = 48.dp)
        val label = @Composable {
            Text(stringResource(provider.open), fontWeight = FontWeight.SemiBold)
            Glyph(Icons.Browser, null, Modifier.padding(start = 8.dp).size(18.dp))
        }
        Step(1, R.string.create_app_password, provider.create)
        // Only the next step is filled.
        if (form.password.isEmpty()) {
            Button(open, button, shape = RoundedCornerShape(8.dp)) { label() }
        } else {
            val colors = ButtonDefaults.outlinedButtonColors(contentColor = palette.accent)
            OutlinedButton(open, button, shape = RoundedCornerShape(8.dp), colors = colors, border = BorderStroke(1.dp, palette.faint)) { label() }
        }
        if (failed) Text(stringResource(R.string.no_browser, provider.page))
        Step(2, provider.paste)
    } else {
        Field(
            R.string.username, form.username, { text -> edit { it.copy(username = text) } },
            KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Email, imeAction = ImeAction.Next),
        )
    }
    var visible by remember { mutableStateOf(false) }
    Field(
        if (provider != null) R.string.app_password else R.string.password, form.password, { text -> edit { it.copy(password = text) } },
        KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = ImeAction.Go), onNext, hidden = !visible, error = error,
        trailing = { TextButton({ visible = !visible }) { Text(stringResource(if (visible) R.string.hide_password else R.string.show_password)) } },
    )
}

@Composable
private fun Step(number: Int, title: Int, text: Int? = null) = Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
    val palette = LocalPalette.current
    Box(Modifier.size(24.dp).clip(CircleShape).background(palette.selected), Alignment.Center) {
        // Has room only for its normal size.
        Text("$number", fontSize = with(LocalDensity.current) { 13.dp.toSp() }, fontWeight = Strong)
    }
    Column {
        Text(stringResource(title), fontWeight = FontWeight.SemiBold)
        if (text != null) Text(stringResource(text), color = palette.faint)
    }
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
        AccountColor.entries.chunked(6).forEach { colors ->
            Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
                colors.forEach { color ->
                    val i = color.ordinal
                    val name = stringResource(color.label)
                    val ring = if (chosen == i) Modifier.border(2.dp, palette.ink, RoundedCornerShape(11.dp)) else Modifier
                    Box(
                        Modifier.size(48.dp).clip(RoundedCornerShape(11.dp)).selectable(chosen == i, role = Role.RadioButton) { onChoose(i) }
                            .semantics { contentDescription = name },
                        Alignment.Center,
                    ) {
                        Box(ring.size(40.dp), Alignment.Center) {
                            Box(Modifier.size(32.dp).clip(RoundedCornerShape(8.dp)).background(palette.account(i)), Alignment.Center) {
                                if (chosen == i) Glyph(Icons.Check, null, tint = palette.background)
                            }
                        }
                    }
                }
            }
        }
        // How it looks in the inbox.
        Row(
            Modifier.fillMaxWidth().padding(top = 6.dp).clip(RoundedCornerShape(8.dp)).background(palette.button).heightIn(min = 48.dp)
                .padding(horizontal = 14.dp).clearAndSetSemantics {},
            Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
        ) {
            AccountBar(palette.account(chosen), Modifier.height(21.dp))
            Text(stringResource(R.string.sample_sender))
            Text(stringResource(R.string.sample_subject), color = palette.faint, maxLines = 1, overflow = TextOverflow.Ellipsis)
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
            form.server.isNullOrBlank() -> R.string.error_no_server
            else -> R.string.error_no_server_typed
        },
    )
    is MailException.NotAllowed -> stringResource(R.string.error_not_allowed)
    is MailException.AuthFailed -> stringResource(if (form.inBrowser) R.string.error_auth_browser else form.provider?.refused ?: R.string.error_auth)
    is MailException.Insecure -> stringResource(R.string.error_insecure)
    is MailException.Offline -> stringResource(R.string.error_offline)
    else -> stringResource(R.string.error_other, error.words)
}
