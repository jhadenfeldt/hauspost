package dev.hadenfeldt.hauspost.ui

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
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.hadenfeldt.hauspost.R

/** What will be shared, so that the user can see it first. The newest is at the bottom, where it opens. */
@Composable
fun LogScreen(text: String, onBack: () -> Unit, onShare: () -> Unit, onClear: () -> Unit, measuring: Boolean = false, onMeasure: (Boolean) -> Unit = {}) = Column(Modifier.fillMaxSize().systemBarsPadding()) {
    val palette = LocalPalette.current
    val lines = remember(text) { text.lines().filter { it.isNotBlank() }.asReversed() }
    TopBar(R.string.log, onBack)
    Text(stringResource(R.string.log_about), Modifier.padding(horizontal = 16.dp, vertical = 8.dp), color = palette.faint)
    Column(Modifier.padding(horizontal = 16.dp)) { SwitchRow(stringResource(R.string.measure), stringResource(R.string.measure_text), measuring, onMeasure) }
    if (lines.isEmpty()) Text(stringResource(R.string.log_empty), Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
    LazyColumn(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 16.dp), reverseLayout = true) {
        items(lines) { Text(it, Modifier.padding(vertical = 2.dp), fontFamily = FontFamily.Monospace, fontSize = 11.sp, lineHeight = 15.sp) }
    }
    Row(Modifier.fillMaxWidth().padding(16.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        TextButton(onClear, enabled = lines.isNotEmpty()) { Text(stringResource(R.string.log_clear)) }
        Button(onShare, Modifier.weight(1f).heightIn(min = 48.dp), enabled = lines.isNotEmpty(), shape = RoundedCornerShape(8.dp)) {
            Text(stringResource(R.string.log_share), fontWeight = FontWeight.SemiBold)
        }
    }
}
