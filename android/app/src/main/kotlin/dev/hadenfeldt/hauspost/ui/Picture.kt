package dev.hadenfeldt.hauspost.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.hadenfeldt.hauspost.Contacts
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Null when the user does not use their contacts here. */
val LocalContacts = staticCompositionLocalOf<Contacts?> { null }

/** The name from the contacts. Not for mail that may be spam, because anyone can write any address into it. */
@Composable
fun knownName(sender: String, address: String, suspicious: Boolean) =
    LocalContacts.current?.takeIf { !suspicious }?.get(address)?.name ?: sender

/** The photo from the contacts, or the first letter of the name. */
@Composable
fun Picture(name: String, address: String, size: Dp, suspicious: Boolean = false) {
    val contacts = LocalContacts.current ?: return
    val palette = LocalPalette.current
    val contact = remember(contacts, address, suspicious) { if (suspicious) null else contacts[address] }
    val photo by produceState(contact?.let(contacts::readyPhoto), contacts, contact) {
        value = contact?.let(contacts::readyPhoto) ?: contact?.let { withContext(Dispatchers.IO) { contacts.photo(it) } }
    }
    // The name is next to it already.
    Box(Modifier.size(size).clip(CircleShape).background(palette.button).clearAndSetSemantics {}, Alignment.Center) {
        val shown = photo
        if (shown != null) {
            Image(shown.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        } else {
            val letter = name.firstOrNull { it.isLetterOrDigit() }?.uppercase() ?: "?"
            Text(letter, color = palette.faint, fontSize = with(LocalDensity.current) { (size * .42f).toSp() }, fontWeight = FontWeight.SemiBold, maxLines = 1)
        }
    }
}
