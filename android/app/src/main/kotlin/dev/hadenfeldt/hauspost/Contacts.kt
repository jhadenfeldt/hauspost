package dev.hadenfeldt.hauspost

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.provider.ContactsContract.CommonDataKinds.Email
import android.util.LruCache
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import androidx.core.net.toUri
import uniffi.hauspost.formatAddress

/** Someone from the phone's contacts, with one of their email addresses. */
data class Contact(val name: String, val address: String, val photo: String? = null)

/** The contacts that have an email address. They are read from the phone and stay on it. */
class Contacts(val all: List<Contact> = emptyList(), private val readPhoto: (String) -> Bitmap? = { null }) {
    // The one with a photo, when two contacts share an address.
    private val byAddress = all.sortedBy { it.photo != null }.associateBy { it.address.lowercase() }
    private val photos = LruCache<String, Bitmap>(200)

    operator fun get(address: String) = byAddress[address.trim().lowercase()]

    /** Uses the disk the first time. */
    fun photo(contact: Contact): Bitmap? {
        val from = contact.photo ?: return null
        return photos[from] ?: readPhoto(from)?.also { photos.put(from, it) }
    }

    /** A photo that was read before, so that it does not flicker. */
    fun readyPhoto(contact: Contact): Bitmap? = contact.photo?.let { photos[it] }

    /**
     * Completes what is typed in an address field. Contacts the user has mail from come first, then
     * other contacts, then other people from [mail], which is in the form of [formatAddress].
     */
    fun complete(typed: String, mail: List<String>): List<String> {
        val start = typed.trim()
        if (start.isEmpty()) return emptyList()
        val found = all.filter { it.fits(start) }.distinctBy { it.address.lowercase() }
        val known = mail.map { bareAddress(it).lowercase() }
        val (written, others) = found.partition { it.address.lowercase() in known }
        val mine = (written.sortedBy { known.indexOf(it.address.lowercase()) } + others.sortedBy { it.name.lowercase() }).map { formatAddress(it.name, it.address) }
        return (mine.take(5) + mail.filter { person -> found.none { it.address.equals(bareAddress(person), true) } }).take(6)
    }

    private fun Contact.fits(start: String) =
        address.startsWith(start, true) || name.startsWith(start, true) || name.split(' ', '-').any { it.startsWith(start, true) }

    /** The addresses of the people that [typed] is the beginning of, in lower case. */
    fun starting(typed: String) = if (typed.isBlank()) emptyList() else all.filter { it.fits(typed.trim()) }.map { it.address.lowercase() }

    /** The names in which any of these words is, by address, to find mail by what the user calls people. */
    fun named(words: String): Map<String, String> {
        val each = words.replace("from:", " ", ignoreCase = true).replace("\"", "").split(' ').filter { it.isNotBlank() }
        return byAddress.filterValues { contact -> each.any { contact.name.contains(it, ignoreCase = true) } }.mapValues { it.value.name }
    }

    companion object {
        private fun settings(context: Context) = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

        fun allowed(context: Context) =
            ContextCompat.checkSelfPermission(context, Manifest.permission.READ_CONTACTS) == PackageManager.PERMISSION_GRANTED

        /** Chosen in the settings, and allowed by Android. */
        fun on(context: Context) = settings(context).getBoolean("contacts", false) && allowed(context)

        fun choose(context: Context, on: Boolean) = settings(context).edit { putBoolean("contacts", on) }

        /** Whether to offer it while writing. Only until the user has decided. */
        fun undecided(context: Context) = !settings(context).contains("contacts")

        fun read(context: Context): Contacts {
            if (!on(context)) return Contacts()
            return Contacts(query(context, Email.CONTENT_URI)) { photo(context, it) }
        }

        /** Only one, for a notification. */
        fun find(context: Context, address: String): Pair<Contact, Bitmap?>? {
            if (address.isBlank() || !on(context)) return null
            val found = query(context, Uri.withAppendedPath(Email.CONTENT_LOOKUP_URI, Uri.encode(address)))
                .filter { it.address.equals(address, true) }
            val contact = found.firstOrNull { it.photo != null } ?: found.firstOrNull() ?: return null
            return contact to contact.photo?.let { photo(context, it) }
        }

        private fun query(context: Context, from: Uri): List<Contact> = try {
            val columns = arrayOf(Email.ADDRESS, Email.DISPLAY_NAME_PRIMARY, Email.PHOTO_THUMBNAIL_URI)
            context.contentResolver.query(from, columns, null, null, null)?.use { rows ->
                buildList {
                    while (rows.moveToNext()) {
                        val address = rows.getString(0)?.trim().orEmpty()
                        if ('@' in address) add(Contact(rows.getString(1)?.trim().orEmpty().ifEmpty { address }, address, rows.getString(2)))
                    }
                }
            }.orEmpty()
        } catch (e: RuntimeException) { // taken away in the meantime, or a broken contacts app
            Log.write("contacts could not be read: ${e.javaClass.simpleName}")
            emptyList()
        }

        private fun photo(context: Context, from: String): Bitmap? = try {
            context.contentResolver.openInputStream(from.toUri())?.use(BitmapFactory::decodeStream)
        } catch (_: java.io.IOException) {
            null
        } catch (_: RuntimeException) {
            null
        }
    }
}

/** "Nora <nora@example.org>, bob@example.org" as "Nora, bob@example.org". */
fun namesOnly(people: String) = people.replace(Regex("""(?<=[^\s,;])\s*<[^<>]*>"""), "").replace(Regex("[<>\"]"), "").trim()

/** The address in `Nora <nora@example.org>`. */
fun bareAddress(person: String) = if (person.endsWith('>')) person.substringAfterLast('<').dropLast(1) else person
