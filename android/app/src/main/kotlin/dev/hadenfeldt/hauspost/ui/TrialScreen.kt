package dev.hadenfeldt.hauspost.ui

import android.text.format.Formatter
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.hadenfeldt.hauspost.R
import dev.hadenfeldt.hauspost.TrialState
import uniffi.hauspost.Account
import uniffi.hauspost.InboxRow

/** Shows how mail would be sorted into Priority and Other, and what that costs on this phone. */
@Composable
fun TrialScreen(
    trial: TrialState, accounts: List<Account>, onBack: () -> Unit, onDownload: () -> Unit, onRemove: () -> Unit,
    onMove: (InboxRow, Boolean) -> Unit,
) = Column(Modifier.fillMaxSize().systemBarsPadding()) {
    val palette = LocalPalette.current
    val context = LocalContext.current
    val byId = accounts.associateBy { it.id }
    TopBar(R.string.priority_trial, onBack)
    LazyColumn(Modifier.weight(1f)) {
        item("about") {
            Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), Arrangement.spacedBy(12.dp)) {
                Text(stringResource(if (trial.ready) R.string.trial_try else R.string.trial_about), color = palette.faint)
                trial.error?.let { ErrorLine(it.words) }
                val size = Formatter.formatShortFileSize(context, trial.size)
                when {
                    trial.downloading -> {
                        LinearProgressIndicator({ trial.downloaded.toFloat() / trial.size.coerceAtLeast(1) }, Modifier.fillMaxWidth())
                        Text(stringResource(R.string.trial_downloading, Formatter.formatShortFileSize(context, trial.downloaded), size), color = palette.faint)
                    }
                    !trial.ready -> Button(onDownload, Modifier.fillMaxWidth().heightIn(min = 48.dp), shape = RoundedCornerShape(8.dp)) {
                        Text(stringResource(R.string.trial_download, size), fontWeight = FontWeight.SemiBold)
                    }
                    trial.read > 0 -> Text(
                        stringResource(R.string.trial_cost, trial.read, trial.sorting / 1000f, trial.sorting / trial.read, trial.opening / 1000f, Formatter.formatShortFileSize(context, trial.memory)),
                        fontSize = 13.sp,
                    )
                }
                if (trial.sortingNow) LinearProgressIndicator(Modifier.fillMaxWidth())
            }
        }
        if (trial.priority.isNotEmpty() || trial.other.isNotEmpty()) {
            item("priority") { Section(stringResource(R.string.priority)) }
            items(trial.priority, key = { "${it.account} ${it.thread}" }) { row ->
                val account = byId[row.account] ?: return@items
                Movable(R.string.move_to_other, Icons.Down, { onMove(row, false) }, Modifier.animateItem()) {
                    NewRow(row, account, showAccount = false) {}
                }
            }
            item("other") { Section(stringResource(R.string.other)) }
            items(trial.other, key = { "${it.account} ${it.thread}" }) { row ->
                val account = byId[row.account] ?: return@items
                Movable(R.string.move_to_priority, Icons.Up, { onMove(row, true) }, Modifier.animateItem()) {
                    SeenRow(row, account, new = true) {}
                }
            }
        }
        if (trial.ready) item("remove") {
            TextButton(onRemove, Modifier.padding(horizontal = 4.dp, vertical = 16.dp)) { Text(stringResource(R.string.trial_remove), color = palette.danger) }
        }
    }
}

@Composable
private fun Movable(label: Int, icon: androidx.compose.ui.graphics.vector.ImageVector, onMove: () -> Unit, modifier: Modifier, row: @Composable () -> Unit) =
    Row(modifier.fillMaxWidth().padding(end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) { row() }
        IconButton(icon, stringResource(label), onMove)
    }
