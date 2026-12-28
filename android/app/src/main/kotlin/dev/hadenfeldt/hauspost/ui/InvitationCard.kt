package dev.hadenfeldt.hauspost.ui

import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.hadenfeldt.hauspost.AnswerState
import dev.hadenfeldt.hauspost.R
import dev.hadenfeldt.hauspost.addToCalendar
import dev.hadenfeldt.hauspost.eventRule
import dev.hadenfeldt.hauspost.eventTime
import uniffi.hauspost.Answer
import uniffi.hauspost.Invitation
import uniffi.hauspost.Purpose

/** Who organizes it has it in the calendar already. */
private fun canBeAdded(event: Invitation) = (event.purpose == Purpose.REQUEST || event.purpose == Purpose.NOTICE) && !event.outdated && !event.organized

/** The event that a mail tells of, above its text. */
@Composable
internal fun InvitationCard(event: Invitation, sender: String, mine: Boolean, state: AnswerState?, onAnswer: (Answer) -> Unit) = Column(
    Modifier.padding(bottom = 14.dp).fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(LocalPalette.current.button).padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = if (canBeAdded(event)) 2.dp else 16.dp),
    Arrangement.spacedBy(4.dp),
) {
    val palette = LocalPalette.current
    val context = LocalContext.current
    val cancelled = event.purpose == Purpose.CANCELLED
    val note = when {
        cancelled -> stringResource(R.string.event_cancelled)
        event.purpose == Purpose.ANSWER -> when (event.answer) {
            Answer.YES -> if (mine) stringResource(R.string.you_answered_yes) else stringResource(R.string.answered_yes, sender)
            Answer.MAYBE -> if (mine) stringResource(R.string.you_answered_maybe) else stringResource(R.string.answered_maybe, sender)
            Answer.NO -> if (mine) stringResource(R.string.you_answered_no) else stringResource(R.string.answered_no, sender)
            null -> null
        }
        event.purpose == Purpose.COUNTER -> stringResource(R.string.event_counter, sender)
        event.outdated -> stringResource(R.string.event_changed)
        else -> null
    }
    if (note != null) Text(note, Modifier.padding(bottom = 4.dp), if (cancelled) palette.danger else palette.accent, fontWeight = FontWeight.SemiBold)
    val gone = if (cancelled) TextDecoration.LineThrough else null
    Text(event.title.ifEmpty { stringResource(R.string.event) }, fontSize = 18.sp, fontWeight = FontWeight.SemiBold, textDecoration = gone, maxLines = 4, overflow = TextOverflow.Ellipsis)
    Text(eventTime(context, event), textDecoration = gone)
    eventRule(context, event)?.let { Text(it, color = palette.faint) }
    if (event.place.isNotEmpty()) Text(withLinks(event.place, palette.accent), color = palette.faint, maxLines = 4, overflow = TextOverflow.Ellipsis)
    // Whoever invites usually writes the mail too.
    if (event.purpose == Purpose.REQUEST && !event.organized && event.organizer.isNotEmpty() && event.organizer != sender) {
        Text(stringResource(R.string.invited_by, event.organizer), color = palette.faint, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
    if (event.canAnswer) Row(Modifier.padding(top = 10.dp).fillMaxWidth().selectableGroup(), Arrangement.spacedBy(8.dp)) {
        for ((answer, text) in listOf(Answer.YES to R.string.answer_yes, Answer.MAYBE to R.string.answer_maybe, Answer.NO to R.string.answer_no)) {
            val chosen = event.answer == answer
            Box(
                Modifier.weight(1f).clip(RoundedCornerShape(8.dp)).background(if (chosen) palette.accent else palette.background)
                    // Another tap on it would only send the same mail again.
                    .selectable(chosen, enabled = !chosen && state != AnswerState.Sending, role = Role.RadioButton) { onAnswer(answer) }.heightIn(min = 48.dp),
                Alignment.Center,
            ) { Text(stringResource(text), color = if (chosen) palette.onAccent else palette.ink, fontWeight = FontWeight.SemiBold) }
        }
    }
    if (state == AnswerState.Failed) Text(stringResource(R.string.answer_failed), Modifier.padding(top = 6.dp).semantics { liveRegion = LiveRegionMode.Polite }, palette.danger)
    if (canBeAdded(event)) LineButton(R.string.add_to_calendar) {
        runCatching { context.startActivity(addToCalendar(event)) }.onFailure { Toast.makeText(context, R.string.no_calendar, Toast.LENGTH_LONG).show() }
    }
}
