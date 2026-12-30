package dev.hadenfeldt.hauspost.ui

import androidx.compose.ui.draw.alpha
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import dev.hadenfeldt.hauspost.Peek
import dev.hadenfeldt.hauspost.R
import uniffi.hauspost.Account

/** The newest message of a conversation, over the inbox. It stays unread. The size is always the same, so that nothing moves while it loads. */
@Composable
fun PeekCard(
    peek: Peek, account: Account, onClose: () -> Unit, onOpen: () -> Unit,
    /** Null when no account can send. */
    onReply: (() -> Unit)?,
    onArchive: () -> Unit, onRead: () -> Unit, onPriority: (Boolean) -> Unit, onSnooze: () -> Unit = {},
) = Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false)) {
    val palette = LocalPalette.current
    val row = peek.row
    Column(Modifier.padding(16.dp).widthIn(max = 520.dp).fillMaxWidth().fillMaxHeight(0.85f).clip(RoundedCornerShape(SheetCorner)).background(palette.raised)) {
        Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(start = Edge, end = Edge, top = Edge, bottom = 8.dp)) {
            Text(
                row.subject.ifEmpty { stringResource(R.string.no_subject) }, Modifier.semantics { heading() },
                fontSize = 20.sp, lineHeight = 26.sp, letterSpacing = (-.3).sp, fontWeight = Strongest, maxLines = 4, overflow = TextOverflow.Ellipsis,
            )
            if (row.possibleSpam) {
                Row(Modifier.padding(top = 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                    Glyph(Icons.Spam, null)
                    Text(stringResource(R.string.possible_spam))
                }
            }
            val message = peek.message
            if (message != null) MessageView(message, account, peek.loading, spam = row.possibleSpam)
            else if (peek.loading) Text(stringResource(R.string.loading_message), Modifier.padding(vertical = 12.dp), color = palette.faint)
        }
        HorizontalDivider(color = palette.line)
        Row(Modifier.padding(4.dp)) {
            val action = Modifier.weight(1f)
            Action(Icons.Browser, R.string.open, action, onClick = onOpen)
            onReply?.let { Action(Icons.Reply, R.string.reply, action, enabled = peek.message?.loaded == true, onClick = it) }
            if (peek.inInbox) Action(Icons.Archive, R.string.archive, action, onClick = onArchive)
            if (peek.inInbox) Action(Icons.Clock, R.string.snooze, action, onClick = onSnooze)
            Action(if (peek.seen) Icons.Unread else Icons.Check, if (peek.seen) R.string.mark_unread else R.string.mark_read, action, onClick = onRead)
            peek.priority?.let {
                Action(Icons.Move, if (it) R.string.to_other else R.string.to_priority, action, if (it) R.string.move_to_other else R.string.move_to_priority) { onPriority(!it) }
            }
        }
    }
}

/** The word on it is short, so [says] can tell a screen reader more. */
@Composable
private fun Action(icon: ImageVector, text: Int, modifier: Modifier, says: Int = text, enabled: Boolean = true, onClick: () -> Unit) {
    val label = stringResource(says)
    Column(
        modifier.clip(RoundedCornerShape(8.dp)).clickable(enabled, role = Role.Button, onClick = onClick).alpha(if (enabled) 1f else .4f).heightIn(min = 60.dp).padding(horizontal = 2.dp, vertical = 8.dp)
            .semantics(mergeDescendants = true) { contentDescription = label },
        Arrangement.spacedBy(4.dp), Alignment.CenterHorizontally,
    ) {
        Glyph(icon, null)
        // Up to six stand side by side. Larger text would break in the middle of a word.
        val size = with(LocalDensity.current) { 12.sp.toDp().coerceAtMost(14.5.dp).toSp() }
        Text(stringResource(text), fontSize = size, lineHeight = size * 1.25f, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
}
