package dev.hadenfeldt.hauspost.ui

import android.text.format.DateFormat
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDefaults
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.SelectableDates
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimeInput
import androidx.compose.material3.TimeInputDefaults
import androidx.compose.material3.TimePicker
import androidx.compose.material3.TimePickerDefaults
import androidx.compose.material3.TimePickerLayoutType
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.hadenfeldt.hauspost.R
import uniffi.hauspost.Draft
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneId
import java.time.ZoneOffset
import java.time.ZonedDateTime

/** Asks for a time to come. [onPick] gets it in milliseconds since 1970. */
@Composable
fun WhenDialog(
    title: Int, onClose: () -> Unit,
    /** Does not put it off any longer. Null when it is not put off. */
    onNow: Pair<Int, () -> Unit>? = null,
    now: ZonedDateTime = ZonedDateTime.now(),
    onPick: (Long) -> Unit,
) {
    var picking by rememberSaveable { mutableStateOf(false) }
    if (picking) return PickTime(onClose, onPick)
    val context = LocalContext.current
    ChoiceDialog(stringResource(title), null, onClose) {
        onNow?.let { (name, act) -> Choice(stringResource(name), onClick = act) }
        val times = remember { timesToChoose(now) }
        times.forEach { (name, at) ->
            // The other names say the day already.
            val today = if (name == R.string.monday_morning) now.toLocalDate() else Instant.ofEpochMilli(at).atZone(now.zone).toLocalDate()
            Choice(stringResource(name), dueTime(context, at, today)) { onPick(at) }
        }
        Choice(stringResource(R.string.pick_time)) { picking = true }
    }
}

/** What can be done with a message that goes out later. Opening it would stop that, so this asks first. */
@Composable
fun ScheduledDialog(draft: Draft, at: Long, onClose: () -> Unit, onEdit: () -> Unit, onSend: (at: Long?) -> Unit) {
    var changing by rememberSaveable { mutableStateOf(false) }
    if (changing) return WhenDialog(R.string.send_later, onClose, R.string.send_now to { onSend(null) }, onPick = onSend)
    ChoiceDialog(stringResource(R.string.sends_at, dueTime(LocalContext.current, at)), draft.subject.ifEmpty { stringResource(R.string.no_subject) }, onClose) {
        Choice(stringResource(R.string.send_now)) { onSend(null) }
        Choice(stringResource(R.string.change_time)) { changing = true }
        Choice(stringResource(R.string.stop_and_edit), onClick = onEdit)
    }
}

@Composable
private fun ChoiceDialog(title: String, text: String?, onClose: () -> Unit, choices: @Composable () -> Unit) = AlertDialog(
    onDismissRequest = onClose,
    title = { Text(title) },
    text = {
        Column(Modifier.verticalScroll(rememberScrollState())) {
            text?.let { Text(it, Modifier.padding(bottom = 8.dp), maxLines = 2, overflow = TextOverflow.Ellipsis) }
            choices()
        }
    },
    confirmButton = { TextButton(onClose) { Text(stringResource(R.string.cancel)) } },
)

@Composable
private fun Choice(name: String, time: String? = null, onClick: () -> Unit) = Row(
    Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).heightIn(min = 48.dp),
    Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
) {
    Text(name, Modifier.weight(1f), LocalPalette.current.ink)
    time?.let { Text(it, color = LocalPalette.current.faint) }
}

/** First the day, then the time. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PickTime(onClose: () -> Unit, onPick: (Long) -> Unit) {
    val today = remember { LocalDate.now() }
    // The calendar counts in days of UTC.
    fun millis(day: LocalDate) = day.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()
    val days = rememberDatePickerState(
        millis(today.plusDays(1)),
        yearRange = today.year..today.year + 5,
        selectableDates = object : SelectableDates {
            override fun isSelectableDate(utcTimeMillis: Long) = utcTimeMillis >= millis(today)
        },
    )
    val time = rememberTimePickerState(8, 0, DateFormat.is24HourFormat(LocalContext.current))
    var choosingTime by rememberSaveable { mutableStateOf(false) }
    var typing by rememberSaveable { mutableStateOf(false) }
    // On its side, a phone has no room for the clock.
    val fits = LocalConfiguration.current.screenHeightDp >= 560
    val day = days.selectedDateMillis?.let { Instant.ofEpochMilli(it).atZone(ZoneOffset.UTC).toLocalDate() }
    if (day == null || !choosingTime) return DatePickerDialog(
        onDismissRequest = onClose,
        confirmButton = { TextButton({ choosingTime = true }, enabled = day != null) { Text(stringResource(R.string.continue_button)) } },
        dismissButton = { TextButton(onClose) { Text(stringResource(R.string.cancel)) } },
        colors = DatePickerDefaults.colors(containerColor = LocalPalette.current.button),
    ) { DatePicker(days, colors = DatePickerDefaults.colors(containerColor = LocalPalette.current.button), showModeToggle = false) }
    val at = day.atTime(LocalTime.of(time.hour, time.minute)).atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()
    val passed = at <= System.currentTimeMillis()
    AlertDialog(
        onDismissRequest = onClose,
        title = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(dueTime(LocalContext.current, at).replaceFirstChar { it.uppercase() }, Modifier.weight(1f))
                if (fits) IconButton(if (typing) Icons.Clock else Icons.Keyboard, stringResource(if (typing) R.string.time_clock else R.string.time_type)) { typing = !typing }
            }
        },
        text = {
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()), horizontalAlignment = Alignment.CenterHorizontally) {
                val behind = LocalPalette.current.background
                val colors = TimePickerDefaults.colors(clockDialColor = behind, timeSelectorContainerColor = behind, periodSelectorContainerColor = behind)
                if (typing || !fits) TimeInput(time, colors = TimeInputDefaults.colors(periodSelectorContainerColor = behind)) else TimePicker(time, colors = colors, layoutType = TimePickerLayoutType.Vertical)
                if (passed) Text(stringResource(R.string.time_passed))
            }
        },
        confirmButton = { TextButton({ onPick(at) }, enabled = !passed) { Text(stringResource(R.string.ok)) } },
        dismissButton = { TextButton({ choosingTime = false }) { Text(stringResource(R.string.back)) } },
    )
}
