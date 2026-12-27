package dev.hadenfeldt.hauspost

import android.Manifest
import android.app.Application
import android.content.ContentProvider
import android.content.ContentValues
import android.database.MatrixCursor
import android.net.Uri
import android.provider.ContactsContract
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], application = Application::class)
class ContactsTest {
    private val context = ApplicationProvider.getApplicationContext<Application>()

    /** Answers like the phone's contacts, one row for each address. */
    class People : ContentProvider() {
        override fun onCreate() = true

        override fun query(uri: Uri, columns: Array<String>?, where: String?, args: Array<String>?, order: String?) = MatrixCursor(columns).apply {
            val all = listOf(listOf("nora@x.example", "Nora", null), listOf("NORA@x.example ", "Nora L.", "content://photo/1"), listOf("no address", "Broken", null), listOf("per@x.example", null, null))
            all.filter { uri.pathSegments.last() == "emails" || it[0]!!.trim().equals(uri.lastPathSegment, true) }.forEach(::addRow)
        }

        override fun getType(uri: Uri) = null
        override fun insert(uri: Uri, values: ContentValues?) = null
        override fun delete(uri: Uri, where: String?, args: Array<String>?) = 0
        override fun update(uri: Uri, values: ContentValues?, where: String?, args: Array<String>?) = 0
    }

    @Test fun readsThemOnlyWhenAllowedAndChosen() {
        Robolectric.setupContentProvider(People::class.java, ContactsContract.AUTHORITY)
        assertTrue(Contacts.undecided(context))
        Contacts.choose(context, true)
        assertTrue(Contacts.read(context).all.isEmpty())
        shadowOf(context).grantPermissions(Manifest.permission.READ_CONTACTS)
        val contacts = Contacts.read(context)
        assertEquals(3, contacts.all.size)
        assertEquals("the one with a photo", "content://photo/1", contacts["Nora@X.example"]?.photo)
        assertEquals("per@x.example", contacts["per@x.example"]?.name)
        assertNull(contacts["someone@x.example"])
        assertEquals("Nora L.", Contacts.find(context, "nora@x.example")?.first?.name)
        assertNull(Contacts.find(context, "someone@x.example"))
        Contacts.choose(context, false)
        assertTrue(Contacts.read(context).all.isEmpty())
        assertNull(Contacts.find(context, "nora@x.example"))
    }

    @Test fun completes() {
        val contacts = Contacts(listOf(Contact("Nora", "nora@lindqvist.example"), Contact("Noah Berg", "noah@berg.example"), Contact("Per-Olof Dahl, Oslo", "per@dahl.example")))
        val mail = listOf("N. B. <NOAH@berg.example>", "Norbert <norbert@x.example>")
        assertEquals(listOf("Noah Berg <noah@berg.example>", "Nora <nora@lindqvist.example>", "Norbert <norbert@x.example>"), contacts.complete("no", mail))
        assertEquals(listOf("\"Per-Olof Dahl, Oslo\" <per@dahl.example>"), contacts.complete("olof", emptyList()))
        assertEquals(emptyList<String>(), contacts.complete(" ", mail))
        assertEquals(listOf(listOf("per@dahl.example"), emptyList()), listOf(contacts.starting("olof"), contacts.starting("")))
        assertEquals(setOf("per@dahl.example"), contacts.named("from:\"olof\"").keys)
    }

    @Test fun aSearchKnowsWhenASenderIsTyped() {
        assertEquals(
            listOf(null, "", "no", "nora li", "nora li", null, null, null, "b"),
            listOf("nora", "x from:", "FROM: no", "from:nora li", "from:\"nora li", "from:\"nora li\"", "from:n@x.org in", "wherefrom:no", "from:n@x.org from:b").map(::typedSender),
        )
        assertEquals("x from:n@x.org ", withSender("x from:no", "Nora <n@x.org>"))
        assertEquals(listOf("x", "x from:y", ""), listOf("x from: ", "x from:y", "from:").map(::withoutEmptySender))
    }
}
