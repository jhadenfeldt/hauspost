package dev.hadenfeldt.hauspost.ui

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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.hadenfeldt.hauspost.Delivery
import dev.hadenfeldt.hauspost.R
import uniffi.hauspost.Account

@Composable
fun NotificationsScreen(
    delivery: Delivery,
    accounts: List<Account>,
    /** Android lets the app show notifications. */
    allowed: Boolean,
    /** Android lets the app keep its connection while the phone sleeps. */
    unrestricted: Boolean,
    onlyPrimary: Boolean,
    onBack: () -> Unit,
    onChoose: (Delivery) -> Unit,
    onAllow: () -> Unit,
    onUnrestrict: () -> Unit,
    onOnlyPrimary: (Boolean) -> Unit,
    onAccount: (Account) -> Unit,
    /** Null when mail is not sorted into Priority and Other. */
    onlyPriority: Boolean? = null,
    onOnlyPriority: (Boolean) -> Unit = {},
) = Column(Modifier.fillMaxSize().systemBarsPadding()) {
    val palette = LocalPalette.current
    TopBar(R.string.notifications, onBack)
    Column(Modifier.verticalScroll(rememberScrollState())) {
        when {
            delivery == Delivery.Off -> Unit
            !allowed -> Warning(R.string.not_allowed, R.string.allow, onAllow)
            delivery == Delivery.Instant && !unrestricted -> Warning(R.string.restricted, R.string.allow, onUnrestrict)
        }
        Heading(R.string.check_for_mail)
        Column(Modifier.selectableGroup()) {
            Choice(R.string.instantly, R.string.instantly_text, delivery == Delivery.Instant) { onChoose(Delivery.Instant) }
            Choice(R.string.regularly, R.string.regularly_text, delivery == Delivery.Regular) { onChoose(Delivery.Regular) }
            Choice(R.string.never, R.string.never_text, delivery == Delivery.Off) { onChoose(Delivery.Off) }
        }
        if (delivery != Delivery.Off) {
            if (accounts.any { it.sorting }) {
                Box(Modifier.padding(horizontal = 16.dp)) {
                    SwitchRow(stringResource(R.string.only_primary), stringResource(R.string.only_primary_text), onlyPrimary, onOnlyPrimary)
                }
            }
            if (onlyPriority != null) {
                Box(Modifier.padding(horizontal = 16.dp)) {
                    SwitchRow(stringResource(R.string.only_priority), stringResource(R.string.only_priority_text), onlyPriority, onOnlyPriority)
                }
            }
            Heading(R.string.sound_by_account)
            accounts.forEach { account ->
                Row(
                    Modifier.fillMaxWidth().clickable(role = Role.Button) { onAccount(account) }.heightIn(min = 52.dp).padding(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically,
                ) {
                    AccountBar(palette.account(account.color.toInt()), Modifier.height(24.dp))
                    Text(account.name, Modifier.weight(1f))
                    Text(stringResource(R.string.change), color = palette.accent, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}

@Composable
private fun Choice(title: Int, text: Int, on: Boolean, onChoose: () -> Unit) = Row(
    Modifier.fillMaxWidth().selectable(on, role = Role.RadioButton, onClick = onChoose).padding(horizontal = 16.dp, vertical = 12.dp),
    horizontalArrangement = Arrangement.spacedBy(14.dp),
) {
    RadioButton(on, null)
    Column(Modifier.weight(1f)) {
        Text(stringResource(title), fontWeight = FontWeight.SemiBold)
        Text(stringResource(text), color = LocalPalette.current.faint)
    }
}

@Composable
private fun Warning(text: Int, button: Int, onClick: () -> Unit) {
    val palette = LocalPalette.current
    Row(
        Modifier.fillMaxWidth().background(palette.button).padding(start = 16.dp, top = 8.dp, end = 8.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(stringResource(text), Modifier.weight(1f))
        TextButton(onClick) { Text(stringResource(button), color = palette.accent, fontWeight = FontWeight.SemiBold) }
    }
}
