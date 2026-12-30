package dev.hadenfeldt.hauspost

import android.app.Application
import android.app.NotificationManager
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.Rule
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import uniffi.hauspost.Category
import uniffi.hauspost.Folder
import uniffi.hauspost.Mail
import uniffi.hauspost.MailException
import uniffi.hauspost.Secrets
import uniffi.hauspost.findServer
import uniffi.hauspost.Answer
import uniffi.hauspost.Unsubscribe
import uniffi.hauspost.signIn
import java.net.HttpURLConnection
import java.net.URI
import java.util.Base64

/** The app's logic and the real engine against `dev/stalwart.sh up`. Runs when HAUSPOST_TEST_SERVER is set. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], application = Application::class)
class StalwartTest {
    @get:Rule val folder = TemporaryFolder()
    private val server = System.getenv("HAUSPOST_TEST_SERVER").orEmpty()

    private class Memory : Secrets {
        val saved = mutableMapOf<String, String>()
        override fun load(key: String) = saved[key]
        override fun save(key: String, secret: String) { saved[key] = secret }
        override fun remove(key: String) { saved -= key }
    }

    private fun jmap(calls: String, user: String = "bob"): String {
        val call = URI("$server/jmap").toURL().openConnection() as HttpURLConnection
        call.setRequestProperty("Authorization", "Basic " + Base64.getEncoder().encodeToString("$user@example.org:hauspost-$user-pw".toByteArray()))
        call.setRequestProperty("Content-Type", "application/json")
        call.doOutput = true
        call.outputStream.use { it.write("""{"using":["urn:ietf:params:jmap:core","urn:ietf:params:jmap:mail"],"methodCalls":[$calls]}""".toByteArray()) }
        return call.inputStream.reader().readText()
    }

    /** With [timePasses], the app's clock moves too. Otherwise it stands still. */
    private fun MailViewModel.until(what: String, timePasses: Boolean = false, condition: (UiState) -> Boolean): UiState {
        val end = System.nanoTime() + 20_000_000_000
        while (!condition(state.value)) {
            check(System.nanoTime() < end) { "Waited for: $what. State: ${state.value}" }
            if (timePasses) shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(10)) else shadowOf(Looper.getMainLooper()).idle()
            Thread.sleep(10)
        }
        return state.value
    }

    @Test fun addReadArchiveAndUndo() {
        assumeTrue(server.isNotEmpty())
        val boxes = org.json.JSONObject(jmap("""["Mailbox/get",{"accountId":"${account()}"},"0"]""")).getJSONArray("methodResponses").getJSONArray(0).getJSONObject(1).getJSONArray("list")
        val inbox = (0..<boxes.length()).map(boxes::getJSONObject).first { it.optString("role") == "inbox" }.getString("id")
        deleteAllMail()
        if ("\"Garten\"" !in boxes.toString()) jmap("""["Mailbox/set",{"accountId":"${account()}","create":{"m":{"name":"Garten"}}},"0"]""")
        jmap("""["Email/set",{"accountId":"${account()}","create":{"m":{"mailboxIds":{"$inbox":true},"subject":"Grüße","from":[{"email":"nora@example.net"}],"bodyStructure":{"type":"text/plain","partId":"1"},"bodyValues":{"1":{"value":"Schöne Feiertage"}}}}},"0"]""")

        val secrets = Memory()
        var scheduled = 0L
        var arranged = 0
        val model = MailViewModel(ApplicationProvider.getApplicationContext(), Dispatchers.IO, { scheduled = it }, { arranged++ }) { Mail.open(folder.root.resolve("mail.db").path, secrets) }
        model.until("start") { it.ready }
        model.startAdding()
        model.edit { it.copy(address = "bob@example.org", server = server) }
        model.nextStep()
        model.until("server found") { it.adding?.step == 2 && !it.adding.busy }
        model.edit { it.copy(password = "wrong") }
        model.nextStep()
        model.until("wrong password refused") { it.adding?.error is MailException.AuthFailed && !it.adding.busy }
        model.edit { it.copy(password = "hauspost-bob-pw") }
        model.nextStep()
        assertEquals("", model.until("signed in") { it.adding?.step == 3 && !it.adding.busy }.adding!!.password)
        model.nextStep()

        val row = model.until("mail") { it.new.size == 1 }.new.single()
        assertTrue(arranged > 0)
        assertEquals(listOf("nora@example.net", "Grüße", "Schöne Feiertage"), listOf(row.sender, row.subject, row.preview))
        model.open(row)
        val open = model.until("text") { it.open?.messages?.singleOrNull()?.loaded == true && it.seen.size == 1 }
        assertEquals("Schöne Feiertage", open.open!!.messages.single().text)

        val checked = model.until("checked") { it.checked != null }.checked!!
        assertTrue("$checked", checked in System.currentTimeMillis() / 1000 - 600..System.currentTimeMillis() / 1000)

        // A notification opens it too, and one for mail that is gone does nothing.
        model.closeConversation()
        model.openFromNotification(row.account, "gone")
        model.openFromNotification(99, row.thread)
        model.openFromNotification(row.account, row.thread)
        assertEquals("Grüße", model.until("opened") { it.open?.loading == false && it.open.messages.size == 1 }.open!!.subject)

        // Reply, close, go on, and take it back before it is sent.
        model.reply(all = false)
        model.until("reply") { model.composing != null }
        model.closeDraft()
        model.until("nothing left of an empty reply") { model.composing == null && it.drafts.isEmpty() }
        model.reply(all = false)
        model.until("reply again") { model.composing != null }
        model.write { it.copy(to = "bob", body = "Danke!", styles = listOf(bold(0, 5))) }
        model.send()
        model.until("wrong address") { model.composing?.error is MailException.BadAddress }
        model.write { it.copy(to = "bob@example.org") }
        model.closeDraft()
        val draft = model.until("draft") { it.drafts.singleOrNull()?.body == "Danke!" && model.composing == null }.drafts.single()
        assertEquals(listOf("Re: Grüße", "Danke!", "Schöne Feiertage", listOf(bold(0, 5))), listOf(draft.subject, draft.body, draft.quote, draft.styles))
        assertTrue(draft.quoteIntro, draft.quoteIntro.endsWith("nora@example.net wrote:"))
        model.until("draft on the server") { it.drafts.singleOrNull()?.onServer == true && draftsOnServer() == 1 }
        model.openDraft(draft.id)
        model.until("draft open") { model.composing != null }

        // Files: one that is fine, one to take away again, and three that cannot be added.
        val app = ApplicationProvider.getApplicationContext<android.app.Application>()
        fun file(name: String, open: () -> java.io.InputStream) = android.net.Uri.parse("content://files.example/$name").also { shadowOf(app.contentResolver).registerInputStreamSupplier(it, open) }
        val own = folder.root.resolve("mail.db").toURI().toString()
        model.attach(listOf(
            file("Plan.csv") { "a;b\n1;2\n".byteInputStream() }, file("wrong.txt") { "x".byteInputStream() }, file("film.mp4") { ByteArray(25_000_001).inputStream() },
            file("gone.txt") { throw java.io.IOException("gone") }, android.net.Uri.parse(own), android.net.Uri.parse("content://${app.packageName}.log/log/x"),
        ))
        model.send() // too early
        assertTrue(!model.composing!!.sending)
        val with = model.until("files") { model.attaching.isEmpty() }.let { model.composing!! }
        assertEquals(listOf("Plan.csv", "wrong.txt"), with.draft.files.map { it.name })
        assertEquals(listOf(listOf("film.mp4"), listOf("gone.txt", "?", "x")), listOf(with.tooLarge, with.unreadable))
        assertEquals(emptyList<String>(), app.cacheDir.list()!!.filter { it.startsWith("picked") })
        model.detach(with.draft.files.last().id)
        model.send()
        model.undo(model.until("waiting") { it.toast is Toast.Sending && it.drafts.single().waiting }.toast!!)
        model.until("back to writing") { model.composing != null && !it.drafts.single().waiting }
        assertEquals("Danke!", model.composing!!.draft.body)
        assertEquals(listOf("Plan.csv"), model.composing!!.draft.files.map { it.name })
        model.send()
        model.until("waiting again") { it.drafts.singleOrNull()?.waiting == true }
        assertEquals(MailViewModel.SEND_DELAY, scheduled)
        shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofSeconds(8)) // the app's clock
        Thread.sleep(MailViewModel.SEND_DELAY) // the engine's clock
        model.syncAll()
        model.until("sent") { it.drafts.isEmpty() }
        model.refresh()
        val answer = model.until("delivered to ourselves") { it.new.size == 1 }.new.single()
        assertEquals("Re: Grüße", answer.subject)
        assertTrue(answer.hasAttachment)
        assertEquals(row.thread, answer.thread)
        model.markSeen(answer)
        model.until("one read conversation") { it.new.isEmpty() && it.seen.size == 1 }

        // Pass it on with its file. Leaving it leaves nothing behind.
        model.open(answer)
        model.until("answer open") { it.open?.messages?.lastOrNull()?.loaded == true && it.open.messages.size > 1 }
        model.forward()
        val passed = model.until("passed on") { model.attaching.isEmpty() && model.composing?.draft?.files?.isNotEmpty() == true }.let { model.composing!!.draft }
        assertEquals(listOf("Fwd: Re: Grüße", "", "Plan.csv", true), listOf(passed.subject, passed.to, passed.files.single().name, passed.quoteFormatted))
        assertTrue(passed.quoteIntro, "From: Bob Example <bob@example.org>" in passed.quoteIntro && passed.quoteIntro.endsWith("To: bob@example.org") && "Danke!" in passed.quote)
        model.closeDraft()
        model.until("nothing passed on") { model.composing == null && it.drafts.isEmpty() }
        model.closeConversation()

        // Another app shares something while a message is being written.
        model.compose()
        model.until("writing") { model.composing != null }
        model.write { it.copy(subject = "Mine") }
        model.share(Shared(subject = "Photo", text = "Look", files = listOf(file("photo.txt") { "p".byteInputStream() })))
        model.until("shared") { model.composing?.draft?.run { subject == "Photo" && body == "Look" && files.size == 1 } == true && model.attaching.isEmpty() }
        assertEquals("Mine", model.until("mine is kept") { it.drafts.size == 2 }.drafts.single { it.id != model.composing!!.draft.id }.subject)
        model.discardDraft()
        model.openDraft(model.until("one left") { it.drafts.size == 1 && model.composing == null }.drafts.single().id)
        model.until("mine again") { model.composing != null }
        model.discardDraft()
        model.until("none left") { it.drafts.isEmpty() && model.composing == null && draftsOnServer() == 0 }

        // One that another mail app left there.
        val box = org.json.JSONObject(jmap("""["Mailbox/query",{"accountId":"${account()}","filter":{"role":"drafts"}},"0"]""")).getJSONArray("methodResponses").getJSONArray(0).getJSONObject(1).getJSONArray("ids").getString(0)
        val left = jmap("""["Email/set",{"accountId":"${account()}","create":{"m":{"mailboxIds":{"$box":true},"keywords":{"${'$'}draft":true},"subject":"Laptop","htmlBody":[{"type":"text/html","partId":"1"}],"bodyValues":{"1":{"value":"<p>Von <b>dort</b></p>"}}}}},"0"]""")
        assertTrue(left, "\"created\"" in left)
        val there = model.until("draft from there") {
            if (it.drafts.isEmpty()) model.syncAll() // one that began earlier can miss it
            it.drafts.size == 1
        }.drafts.single()
        assertEquals(listOf("Laptop", "Von dort", false, listOf(bold(4, 8))), listOf(there.subject, there.body, there.formatted, there.styles))
        model.openDraft(there.id)
        model.until("open") { model.composing != null }
        model.discardDraft()
        model.until("gone there too") { it.drafts.isEmpty() && draftsOnServer() == 0 }

        // Unread again, and read, by swiping.
        val read = model.state.value.seen.single()
        model.swipe(read, Swipe.Read, seen = true)
        model.until("unread") { it.new.size == 1 && it.seen.isEmpty() }
        model.swipe(read, Swipe.Read, seen = false)
        model.until("read again") { it.new.isEmpty() && it.seen.size == 1 }

        val named = model.state.value.accounts.single()
        model.editAccount(named.id)
        model.saveAccount(named.copy(name = "Büro", color = 2u, inUnified = false))
        assertEquals(2.toUByte(), model.state.value.accounts.single().color) // without waiting
        model.until("renamed") { it.accounts.single().name == "Büro" && it.editing == null && it.seen.isEmpty() } // not in All
        model.saveAccount(named)
        model.until("named back") { it.accounts.single() == named && it.seen.size == 1 }

        // Spam, and back.
        model.markSpam(row.account, row.thread)
        model.until("spam") { it.seen.isEmpty() && (it.toast as? Toast.Moved)?.how == Move.Spam }
        model.showFolder(Folder.Spam)
        val caught = model.until("in Spam") { it.folder?.rows?.size == 1 }.folder!!.rows.single().row
        model.open(caught)
        model.until("spam open") { it.open?.spam == true && it.open.messages.isNotEmpty() }
        model.markNotSpam(caught.account, caught.thread)
        model.dismiss(model.until("not spam") { it.folder?.rows?.isEmpty() == true && it.seen.size == 1 && it.open == null && it.toast != null }.toast!!)
        model.closeFolder()

        model.archive(row.account, row.thread)
        val toast = model.until("archived") { it.toast != null && it.seen.isEmpty() && it.open == null }.toast!!
        model.undo(toast)
        model.until("back again") { it.seen.size == 1 && it.toast == null }

        // To a folder, to another place from there, and back.
        val garten = model.until("folders") { it.folders.isNotEmpty() }.folders.single { it.name == "Garten" }
        val garden = Folder.Own(garten.account, garten.mailbox)
        model.open(row)
        model.until("open to move") { it.open?.messages?.isNotEmpty() == true }
        model.move(garden, garten.name)
        assertEquals("Garten", (model.until("moved") { it.seen.isEmpty() && it.open == null && it.toast != null }.toast as Toast.Moved).to)
        model.showFolder(garden)
        model.until("first page") { it.folder?.run { !loading && more } == true }
        model.loadMoreOfFolder()
        val inGarden = model.until("in the folder") { it.folder?.run { !loading && !more && !failed && rows.size == 1 } == true }.folder!!.rows.single()
        assertTrue(inGarden.seen)
        model.open(inGarden.row)
        model.until("open from the folder") { it.open?.from == garden && !it.open.inInbox && it.open.messages.isNotEmpty() && !it.open.loading }
        model.delete(row.account, row.thread, garden)
        model.until("deleted") { it.folder?.rows?.isEmpty() == true && it.open == null }
        model.showFolder(Folder.Trash)
        val binned = model.until("in Trash") { state -> state.folder?.rows?.any { it.row.thread == row.thread } == true }.folder!!.rows.single { it.row.thread == row.thread }.row
        model.open(binned)
        model.until("open from Trash") { it.open?.setAside == true && it.open.messages.isNotEmpty() }
        model.move(Folder.Inbox, "Inbox")
        model.dismiss(model.until("back in the inbox") { it.seen.size == 1 && it.open == null && it.toast != null }.toast!!)
        model.closeFolder()

        // Search, first here and then on the server.
        model.showSearch()
        model.search("grüße")
        model.until("found here") { it.search?.rows?.isNotEmpty() == true }
        model.search("gr")
        model.search("feiertage")
        val hit = model.until("found", timePasses = true) { it.search?.run { !busy && onServer.values.flatten().isNotEmpty() } == true }.search!!
        assertEquals(emptySet<Long>(), hit.failed)
        assertEquals(row.thread, hit.rows.single().row.thread)
        model.search("feiertage", attached = true)
        model.until("found with attachment", timePasses = true) { it.search?.run { attached && !busy && rows.size == 1 } == true }
        model.search("feiertage", attached = false)
        val again = model.until("found again", timePasses = true) { it.search?.run { !attached && !busy && rows.size == 1 } == true }
        model.open(again.search!!.rows.single().row)
        model.until("open from search") { it.open?.loading == false }
        model.closeConversation()
        assertTrue(model.state.value.search != null)

        // Mail that is not in the inbox can be deleted too, but not archived.
        model.archive(row.account, row.thread)
        model.until("archived again") { it.seen.isEmpty() && it.toast != null }
        model.open(again.search!!.rows.single().row)
        assertTrue(!model.until("open from the archive") { it.open?.loading == false }.open!!.inInbox)
        model.delete(row.account, row.thread)
        val deleted = model.until("deleted") { it.search?.rows?.isEmpty() == true && it.toast != null && it.open == null }.toast!!
        model.undo(deleted)
        model.until("found once more") { it.search?.rows?.size == 1 }
        model.archive(row.account, row.thread) // nothing to do, so nothing to say
        model.until("synced") { it.toast == null }
        // By sender, with what the phone knows.
        model.search("from:")
        model.until("senders") { "nora@example.net" in it.search?.people.orEmpty().map(::bareAddress) }
        assertTrue(!model.state.value.search!!.asked)
        model.search("from:nor")
        val person = model.until("sender") { it.search?.people?.size == 1 }.search!!.people.single()
        model.search(withSender(model.searchText, person))
        model.until("mail of the sender", timePasses = true) { it.search?.run { people.isEmpty() && !busy && rows.isNotEmpty() } == true }
        model.closeSearch()

        // Two taps start one message, and a notification closes the settings.
        model.compose()
        model.compose()
        model.until("writing") { model.composing != null }
        model.closeDraft()
        model.until("no empty draft") { model.composing == null && it.drafts.isEmpty() }
        model.showSettings(true)
        model.showInboxSettings(true)
        model.openFromNotification(row.account, row.thread)
        model.until("opened from the settings") { it.open?.messages?.isNotEmpty() == true && !it.showSettings && !it.showInboxSettings }
        model.closeConversation()

        model.removeAccount(row.account)
        model.until("removed") { it.accounts.isEmpty() }
        assertTrue(secrets.saved.isEmpty())
    }

    @Test fun showsTheLog() {
        Log.start(ApplicationProvider.getApplicationContext())
        repeat(3000) { Log.write("line $it") }
        val model = MailViewModel(ApplicationProvider.getApplicationContext(), Dispatchers.IO) { Mail.open(folder.root.resolve("mail.db").path, Memory()) }
        model.showLog(true)
        val text = model.until("log") { it.log.orEmpty().isNotEmpty() }.log!!
        assertTrue(text, "---- Hauspost" in text && "line 2999" in text)
        model.clearLog()
        model.until("cleared") { it.log != null && "line 2999" !in it.log }
    }

    /** [headers] are more JMAP properties of the message, each with a comma at the end. */
    private fun receive(subject: String, from: String = "nora@example.net", headers: String = "") {
        val now = java.time.Instant.now().truncatedTo(java.time.temporal.ChronoUnit.SECONDS)
        jmap("""["Email/set",{"accountId":"${account()}","create":{"m":{"mailboxIds":{"${inbox()}":true},"subject":"$subject","receivedAt":"$now",$headers"from":[{"name":"Nora","email":"$from"}],"bodyStructure":{"type":"text/plain","partId":"1"},"bodyValues":{"1":{"value":"Text of $subject"}}}}},"0"]""")
    }

    private val automatic = """"header:Auto-Submitted:asText":"auto-generated","""
    private val advertising = """"header:List-Unsubscribe:asRaw":" <https://example.net/u>","""

    @Test fun sortsTheInbox() {
        assumeTrue(server.isNotEmpty())
        deleteAllMail()
        receive("Hello")
        receive("Parcel", "parcel@example.net", automatic)
        receive("Statement", "bank@example.net", automatic)
        receive("Spring", "garden@example.net", advertising)
        val database = folder.root.resolve("mail.db").path
        val secrets = Memory()
        val mail = Mail.open(database, secrets)
        val bob = mail.addAccount(signIn("bob@example.org", findServer("", server), "bob@example.org", "hauspost-bob-pw"), account(), "Work", 1u, true)
        while (mail.sync(bob)) Unit
        // From here on without a server, because all of this must work offline.
        val password = secrets.saved.toMap()
        secrets.saved.clear()
        val model = MailViewModel(ApplicationProvider.getApplicationContext(), Dispatchers.IO) { Mail.open(database, secrets) }
        fun subjects(rows: List<uniffi.hauspost.InboxRow>) = rows.map { it.subject }.toSet()

        val start = model.until("sorted") { it.ready }
        assertEquals(setOf("Hello"), subjects(start.new))
        assertEquals(mapOf(Category.UPDATES to 2, Category.PROMOTIONS to 1), start.groups)
        // Each says who wrote, once.
        for ((group, senders) in start.groupSenders) {
            assertTrue("$group $senders", senders.isNotEmpty() && senders.none { it.isEmpty() } && senders == senders.distinct() && senders.size <= start.groups.getValue(group))
        }
        assertEquals(null, start.checked)
        assertEquals(mapOf(null to 1, bob to 1), start.counts)

        // Archive a group, and bring it back.
        model.showGroup(Category.UPDATES)
        assertEquals(setOf("Parcel", "Statement"), subjects(model.until("group") { it.grouped.size == 2 }.grouped))
        model.archiveGroup()
        val toast = model.until("archived") { it.group == null && it.toast != null && Category.UPDATES !in it.groups }.toast as Toast.Moved
        assertEquals(2, toast.conversations)
        model.undo(toast)
        model.until("back") { it.groups[Category.UPDATES] == 2 }

        // Without Updates, its mail is in Primary.
        model.showCategory(Category.UPDATES, false)
        model.until("off") { it.categories == listOf(Category.PROMOTIONS) && it.new.size == 3 && Category.UPDATES !in it.groups }
        model.showCategory(Category.UPDATES, true)
        model.until("on again") { it.new.size == 1 && it.groups[Category.UPDATES] == 2 }

        // Always put a sender in Primary, and leave it to the app again.
        model.showGroup(Category.PROMOTIONS)
        val spring = model.until("promotions") { it.grouped.size == 1 }.grouped.single()
        model.open(spring)
        assertEquals(Category.PROMOTIONS, model.until("open") { it.open?.sorting != null }.open!!.sorting!!.category)
        model.sortSender(Category.PRIMARY)
        model.until("chosen") { it.open?.sorting?.rule == Category.PRIMARY && it.open.sorting.category == Category.PRIMARY }
        model.closeConversation()
        model.markSeen(spring, seen = false)
        model.until("in New") { subjects(it.new) == setOf("Hello", "Spring") && it.groups.keys == setOf(Category.UPDATES) && it.group == Category.PROMOTIONS && it.grouped.isEmpty() }
        model.open(spring)
        model.until("open again") { it.open?.sorting?.sender == "garden@example.net" }
        model.sortSender(null)
        model.until("automatic") { it.open?.sorting?.rule == null && it.open?.sorting?.category == Category.PROMOTIONS }
        model.closeConversation()

        // Read a group at once. Seen has everything.
        model.showGroup(Category.UPDATES)
        model.until("group again") { it.grouped.size == 2 }
        model.markGroupSeen()
        model.until("all read") { it.groups.isEmpty() && subjects(it.seen) == setOf("Parcel", "Statement", "Spring") }

        // Off for this account.
        model.markSeen(spring, seen = false)
        model.until("unread") { it.groups == mapOf(Category.PROMOTIONS to 1) }
        val account = model.state.value.accounts.single()
        model.saveAccount(account.copy(sorting = false))
        model.until("not sorted") { subjects(it.new) == setOf("Hello", "Spring") && it.groups.isEmpty() && it.counts[bob] == 2 }

        // With a connection again, the server hears of it.
        secrets.saved += password
        model.refresh()
        model.until("synced") { !it.refreshing && it.problems.isEmpty() }
        assertEquals(2, org.json.JSONObject(jmap("""["Email/query",{"accountId":"${account()}","filter":{"notKeyword":"${'$'}seen"}},"0"]""")).getJSONArray("methodResponses").getJSONArray(0).getJSONObject(1).getJSONArray("ids").length())
    }

    private fun deleteAllMail() {
        jmap("""["Email/query",{"accountId":"${account()}"},"0"],["Email/set",{"accountId":"${account()}","#destroy":{"resultOf":"0","name":"Email/query","path":"/ids"}},"1"]""")
    }

    private fun bold(start: Int, end: Int) = uniffi.hauspost.Span(start.toUInt(), end.toUInt(), uniffi.hauspost.Style.Bold)

    private fun draftsOnServer() =
        org.json.JSONObject(jmap("""["Email/query",{"accountId":"${account()}","filter":{"hasKeyword":"${'$'}draft"}},"0"]""")).getJSONArray("methodResponses").getJSONArray(0).getJSONObject(1).getJSONArray("ids").length()

    private fun inbox(): String {
        val boxes = org.json.JSONObject(jmap("""["Mailbox/get",{"accountId":"${account()}"},"0"]""")).getJSONArray("methodResponses").getJSONArray(0).getJSONObject(1).getJSONArray("list")
        return (0..<boxes.length()).map(boxes::getJSONObject).first { it.optString("role") == "inbox" }.getString("id")
    }

    /** Set HAUSPOST_MODEL to a folder that has the model. See `core/src/priority`. */
    @Test fun filesAreDownloadedAndSaved() {
        assumeTrue(server.isNotEmpty())
        deleteAllMail()
        val context = ApplicationProvider.getApplicationContext<Application>()
        val box = org.json.JSONObject(jmap("""["Mailbox/query",{"accountId":"${account()}","filter":{"role":"inbox"}},"0"]""")).getJSONArray("methodResponses").getJSONArray(0).getJSONObject(1).getJSONArray("ids").getString(0)
        jmap("""["Email/set",{"accountId":"${account()}","create":{"m":{"mailboxIds":{"$box":true},"subject":"Plan","from":[{"email":"nora@example.net"}],"bodyStructure":{"type":"multipart/mixed","subParts":[{"type":"text/plain","partId":"1"},{"type":"text/csv","partId":"2","name":"Plan.csv","disposition":"attachment"}]},"bodyValues":{"1":{"value":"Hier"},"2":{"value":"a;b"}}}}},"0"]""")
        val mail = Mail.open(folder.root.resolve("mail.db").path, Memory())
        val bob = mail.addAccount(signIn("bob@example.org", findServer("", server), "bob@example.org", "hauspost-bob-pw"), account(), "Work", 1u, true)
        while (mail.sync(bob)) Unit
        val model = MailViewModel(context, Dispatchers.IO) { mail }
        val row = model.until("mail") { it.new.size == 1 }.new.single()
        assertTrue(row.hasAttachment)
        model.open(row)
        val message = model.until("files") { it.open?.messages?.singleOrNull()?.attachments?.size == 1 }.open!!.messages.single()
        val file = message.attachments.single()
        assertEquals("Plan.csv" to "text/csv", file.name to file.kind)
        model.openFile(message.id, 0, file)
        val ready = model.until("downloaded") { it.open?.fileToOpen != null }.open!!.fileToOpen!!
        assertEquals(listOf("Plan.csv", "a;b", "text/csv"), listOf(ready.file.name, ready.file.readText(), ready.kind))
        model.fileOpened(worked = false)
        model.until("no app for it") { (it.toast as? Toast.Note)?.text == R.string.file_no_app && it.open?.fileToOpen == null }
        val copy = folder.root.resolve("copy.csv")
        model.saveFile(message.id, 0, file, android.net.Uri.fromFile(copy))
        model.until("saved") { (it.toast as? Toast.Note)?.text == R.string.file_saved }
        assertEquals("a;b", copy.readText())

        // One that cannot be had says so.
        model.openFile(message.id, 7, file)
        model.until("failed") { it.open?.files?.get(FileKey(message.id, 7)) == FileState.Failed }
        model.removeAccount(bob)
        model.until("removed") { it.accounts.isEmpty() }
        assertTrue(!ready.file.exists())
    }

    @Test fun whatMattersIsApart() {
        val files = System.getenv("HAUSPOST_MODEL").orEmpty()
        assumeTrue(server.isNotEmpty() && files.isNotEmpty())
        deleteAllMail()
        receive("Kannst du bis Freitag antworten?")
        receive("Newsletter: Angebote im Januar", "news@example.net")
        val context = ApplicationProvider.getApplicationContext<Application>()
        val installed = App.priorityFolder(context).apply { mkdirs() }
        java.io.File(files).listFiles()!!.filter { it.name != "choices.json" }.forEach { java.nio.file.Files.createSymbolicLink(installed.toPath().resolve(it.name), it.toPath()) }
        val mail = Mail.open(folder.root.resolve("mail.db").path, Memory())
        val bob = mail.addAccount(signIn("bob@example.org", findServer("", server), "bob@example.org", "hauspost-bob-pw"), account(), "Work", 1u, true)
        listOf(Category.UPDATES, Category.PROMOTIONS).forEach { mail.showCategory(it, false) }
        while (mail.sync(bob)) Unit
        val asked = "Kannst du bis Freitag antworten?"
        val news = "Newsletter: Angebote im Januar"

        val model = MailViewModel(context, Dispatchers.IO) { mail }
        fun shows(state: UiState, vararg subjects: String) = state.page.map { it.subject }.toSet() == subjects.toSet()
        model.until("sorted") { shows(it, asked) && it.halves == Halves(1, 1) && it.counts[bob] == 1 && !it.priority.sorting }
        model.showOther(true)
        assertTrue(shows(model.state.value, news)) // at once, without reading anything
        val row = model.state.value.page.single()

        // A look at it leaves it unread, and offers to move it.
        model.peek(row, seen = false)
        val peek = model.until("preview") { it.peek?.run { !loading && message?.loaded == true } == true }.peek!!
        assertEquals("Text of $news" to false, peek.message!!.text to peek.priority)
        assertEquals(1, model.state.value.page.size)
        model.closePeek()
        model.choosePriority(row.account, row.thread, true)
        val toast = model.until("moved") { it.page.isEmpty() && it.halves == Halves(2, 0) && it.toast != null }.toast!!
        model.undo(toast)
        model.until("moved back") { shows(it, news) && it.toast == null }

        // Measuring starts when it is turned on, and says nothing about the mail.
        model.measure(true)
        model.until("nothing measured before") { it.measuring && "times usual" in it.log.orEmpty() }
        model.toggleTab(row.account)
        model.toggleTab(row.account)
        model.until("measured") { listOf("tap an account, until its mail shows", "inbox: read all").all { what -> what in uniffi.hauspost.measurements() } }
        model.showLog(true)
        val times = model.until("the table") { "inbox: read all" in it.log.orEmpty() }.log!!
        assertTrue("reading: used, line" in times && "database: " in times && news !in times)
        model.measure(false)
        model.until("off") { !it.measuring && it.log?.contains("times usual") == false }
        model.showLog(false)

        // Marks only this page as read. The open conversation can be moved too.
        model.markAllSeen()
        model.until("read") { it.halves == Halves(1, 0) && it.pageSeen.size == 1 && it.seen.isEmpty() }
        model.open(row)
        model.until("open") { it.open?.priority == false && it.peek == null }
        model.choosePriority(row.account, row.thread, true, tell = false)
        model.until("in Priority") { it.open?.priority == true }
        model.closeConversation()
        model.showOther(false)

        // Notifications can be only for what matters.
        val notifier = Notifier(context, mail)
        val manager = context.getSystemService(NotificationManager::class.java)
        fun shown() = manager.activeNotifications.filter { "/" in it.tag }.map { it.notification.extras.getString("android.text") }.toSet()
        receive("Können wir morgen kurz telefonieren?")
        receive("20 % Rabatt auf alles, nur heute", "sale@example.net")
        while (mail.sync(bob)) Unit
        val sorter = uniffi.hauspost.Priority(mail, installed.path)
        while (sorter.sort(20u)) Unit
        notifier.update()
        assertEquals(setOf("Können wir morgen kurz telefonieren?", "20 % Rabatt auf alles, nur heute"), shown())
        Delivery.setOnlyPriority(context, true)
        notifier.update()
        assertEquals(setOf("Können wir morgen kurz telefonieren?"), shown())

        // Off for the account, and then altogether.
        val account = model.state.value.accounts.single()
        model.saveAccount(account.copy(priority = false))
        model.until("one list") { it.halves == null && it.new.size == 3 }
        model.saveAccount(account)
        model.until("two again") { it.halves != null }
        model.removeModel()
        model.until("removed") { !it.priority.ready && it.halves == null && it.new.size == 3 && it.counts[bob] == 3 }
        assertTrue(java.io.File(files).listFiles()!!.isNotEmpty())
    }

    @Test fun unsubscribes() {
        assumeTrue(server.isNotEmpty())
        deleteAllMail()
        receive("Spring", "garden@example.net", """"header:List-Unsubscribe:asRaw":" <mailto:bob@example.org?subject=leave%20garden>",""")
        val mail = Mail.open(folder.root.resolve("mail.db").path, Memory())
        val bob = mail.addAccount(signIn("bob@example.org", findServer("", server), "bob@example.org", "hauspost-bob-pw"), account(), "Work", 1u, true)
        while (mail.sync(bob)) Unit
        val model = MailViewModel(ApplicationProvider.getApplicationContext(), Dispatchers.IO) { mail }
        model.until("start") { it.ready }
        model.showGroup(Category.PROMOTIONS)
        model.open(model.until("newsletter") { it.grouped.size == 1 }.grouped.single())
        val message = model.until("open") { it.open?.loading == false && it.open.messages.singleOrNull()?.loaded == true }.open!!.messages.single()
        assertEquals(Unsubscribe.Ask("bob@example.org", null), message.unsubscribe)
        model.unsubscribe(message.id)
        model.until("asked") { it.open?.unsubscribing == mapOf(message.id to Unsubscribing.Asked) && it.drafts.isEmpty() }
        val end = System.nanoTime() + 20_000_000_000
        while (mail.inbox(emptyList(), false, 0u, 9u).none { it.subject == "leave garden" }) {
            check(System.nanoTime() < end) { "The message to unsubscribe did not arrive" }
            Thread.sleep(200)
            mail.sync(bob)
        }
    }

    @Test fun answersAnInvitation() {
        assumeTrue(server.isNotEmpty())
        deleteAllMail()
        val event = """BEGIN:VCALENDAR\\r\\nMETHOD:REQUEST\\r\\nBEGIN:VEVENT\\r\\nUID:walk3@x\\r\\nDTSTART:29990105T090000Z\\r\\nSUMMARY:Walk\\r\\nORGANIZER:mailto:bob@example.org\\r\\nATTENDEE:mailto:team@example.org\\r\\nEND:VEVENT\\r\\nEND:VCALENDAR"""
            .replace("\\\\", "\\")
        jmap("""["Email/set",{"accountId":"${account()}","create":{"m":{"mailboxIds":{"${inbox()}":true},"subject":"Walk","from":[{"name":"Nora","email":"nora@example.net"}],"bodyStructure":{"type":"multipart/alternative","subParts":[{"type":"text/plain","partId":"1"},{"type":"text/calendar","partId":"2"}]},"bodyValues":{"1":{"value":"Come"},"2":{"value":"$event"}}}}},"0"]""")
        val mail = Mail.open(folder.root.resolve("mail.db").path, Memory())
        val bob = mail.addAccount(signIn("bob@example.org", findServer("", server), "bob@example.org", "hauspost-bob-pw"), account(), "Work", 1u, true)
        while (mail.sync(bob)) Unit
        val model = MailViewModel(ApplicationProvider.getApplicationContext(), Dispatchers.IO) { mail }
        model.open(model.until("start") { it.ready && it.new.size == 1 }.new.single())
        // This user organizes it, so there is nothing to answer.
        val own = model.until("open") { it.open?.messages?.singleOrNull()?.invitation != null }.open!!.messages.single()
        assertTrue(own.invitation!!.organized && !own.invitation!!.canAnswer)

        deleteAllMail()
        jmap("""["Email/set",{"accountId":"${account()}","create":{"m":{"mailboxIds":{"${inbox()}":true},"subject":"Walk","from":[{"name":"Nora","email":"nora@example.net"}],"bodyStructure":{"type":"multipart/alternative","subParts":[{"type":"text/plain","partId":"1"},{"type":"text/calendar","partId":"2"}]},"bodyValues":{"1":{"value":"Come"},"2":{"value":"${event.replace("mailto:bob@", "mailto:alice@").replace("walk3", "walk4")}"}}}}},"0"]""")
        while (mail.sync(bob)) Unit
        model.open(mail.inbox(emptyList(), false, 0u, 9u).single())
        val message = model.until("invitation") { it.open?.loading == false && it.open.messages.singleOrNull()?.invitation?.canAnswer == true }.open!!.messages.single()
        model.answerInvitation(message.id, Answer.MAYBE)
        val after = model.until("answered") { it.open?.answering?.isEmpty() == true && it.open.messages.first().invitation?.answer == Answer.MAYBE && it.drafts.isEmpty() }
        assertEquals("Walk", after.open!!.subject)
        val find = """["Email/query",{"accountId":"${account("alice")}","filter":{"subject":"Tentative"}},"0"]"""
        val end = System.nanoTime() + 20_000_000_000
        while (org.json.JSONObject(jmap(find, "alice")).getJSONArray("methodResponses").getJSONArray(0).getJSONObject(1).getJSONArray("ids").length() == 0) {
            check(System.nanoTime() < end) { "The answer did not arrive" }
            Thread.sleep(200)
        }
    }

    @Test fun aFolderOfOneAccount() {
        assumeTrue(server.isNotEmpty())
        val mail = Mail.open(folder.root.resolve("mail.db").path, Memory())
        // The mail of one is all older than the first page of the other.
        val (bob, carol) = listOf("bob" to 130, "carol" to 3).map { (user, count) ->
            val id = account(user)
            jmap("""["Email/query",{"accountId":"$id"},"0"],["Email/set",{"accountId":"$id","#destroy":{"resultOf":"0","name":"Email/query","path":"/ids"}},"1"]""", user)
            val trash = org.json.JSONObject(jmap("""["Mailbox/query",{"accountId":"$id","filter":{"role":"trash"}},"0"]""", user)).getJSONArray("methodResponses").getJSONArray(0).getJSONObject(1).getJSONArray("ids").getString(0)
            val start = java.time.Instant.parse(if (user == "bob") "2026-01-01T00:00:00Z" else "2020-01-01T00:00:00Z")
            val all = (1..count).joinToString(",") { """"m$it":{"mailboxIds":{"$trash":true},"subject":"$user $it","receivedAt":"${start.plusSeconds(it * 60L)}","from":[{"email":"nora@example.net"}],"bodyStructure":{"type":"text/plain","partId":"1"},"bodyValues":{"1":{"value":"Text"}}}""" }
            assertTrue("\"created\"" in jmap("""["Email/set",{"accountId":"$id","create":{$all}},"0"]""", user))
            mail.addAccount(signIn("$user@example.org", findServer("", server), "$user@example.org", "hauspost-$user-pw"), id, user, 1u, true)
        }
        listOf(bob, carol).forEach { while (mail.sync(it)) Unit }
        val model = MailViewModel(ApplicationProvider.getApplicationContext(), Dispatchers.IO) { mail }
        model.until("start") { it.ready }
        model.showFolder(Folder.Trash)
        val first = model.until("first page") { it.folder?.run { !loading && more } == true }.folder!!.rows
        assertTrue(first.isNotEmpty() && first.size < 130 && first.all { it.row.account == bob })

        // Nothing holds back what is there of the other.
        model.showListTab(carol)
        val hers = model.until("hers") { it.folder?.run { !loading && rows.isNotEmpty() } == true }.folder!!
        assertEquals(listOf("carol 3", "carol 2", "carol 1"), hers.rows.map { it.row.subject })
        model.loadMoreOfFolder()
        assertEquals(hers.rows, model.until("no more of hers") { it.folder?.run { !loading && !more } == true }.folder!!.rows)
        assertTrue(!model.state.value.folder!!.failed)
        model.showListTab(bob)
        // No more was loaded of the one that was hidden.
        assertEquals(first, model.until("his") { it.folder?.run { !loading && more } == true }.folder!!.rows)
        val his = model.until("all of his") {
            if (it.folder?.more == true) model.loadMoreOfFolder() // as the end of the list does
            it.folder?.run { !loading && !more } == true
        }
        assertEquals(130, his.folder!!.rows.size)
        model.toggleListTab(carol)
        model.until("both") { it.folder?.run { !loading && rows.size == 133 } == true }
        // Another folder starts with all.
        model.showFolder(Folder.Spam)
        model.until("spam") { it.listTabs.isEmpty() && it.folder?.run { !loading && rows.isEmpty() && !failed } == true }
    }

    @Test fun snoozesAndSendsLater() {
        assumeTrue(server.isNotEmpty())
        deleteAllMail()
        receive("First")
        receive("Second")
        val context = ApplicationProvider.getApplicationContext<Application>()
        val manager = context.getSystemService(NotificationManager::class.java)
        val mail = Mail.open(folder.root.resolve("mail.db").path, Memory())
        val bob = mail.addAccount(signIn("bob@example.org", findServer("", server), "bob@example.org", "hauspost-bob-pw"), account(), "Work", 1u, true)
        while (mail.sync(bob)) Unit
        val notifier = Notifier(context, mail)
        fun shown() = manager.activeNotifications.map { it.notification.extras }.associate { it.getString("android.title") to it.getString("android.subText") }
        var wakeAt: Long? = null
        val model = MailViewModel(context, Dispatchers.IO, wakeAt = { wakeAt = it }) { mail }
        fun soon(seconds: Long = 2) = System.currentTimeMillis() + seconds * 1000

        val row = model.until("mail") { it.new.size == 2 }.new.single { it.subject == "First" }
        model.swipe(row, Swipe.Snooze, seen = false)
        assertEquals(Snoozing(bob, row.thread, null), model.state.value.snoozing)
        val far = soon(3600)
        model.snooze(far)
        val away = model.until("snoozed") { it.new.size == 1 && it.snoozed.size == 1 && it.toast is Toast.Snoozed && wakeAt == far }
        assertEquals(null, away.snoozing)
        model.undo(away.toast!!)
        model.until("undone") { it.new.size == 2 && it.snoozed.isEmpty() && wakeAt == null }

        model.open(row)
        model.until("read") { state -> state.open?.messages?.singleOrNull()?.loaded == true && state.new.size == 1 }
        model.chooseSnooze(bob, row.thread)
        model.snooze(far)
        model.until("closed") { it.open == null && it.seen.isEmpty() && it.snoozed.size == 1 }
        model.open(row)
        model.until("says so") { it.open?.snoozedUntil == far }
        model.chooseSnooze(bob, row.thread)
        assertEquals(far, model.state.value.snoozing!!.until)
        val near = soon()
        model.snooze(near)
        model.until("sooner") { wakeAt == near }
        Thread.sleep(2100)
        assertTrue(mail.wake())
        notifier.update()
        assertEquals(mapOf("1 new message" to "Work", "Nora" to "Work · Was snoozed"), shown())
        model.showChanges()
        assertEquals("First", model.until("back on top") { it.new.size == 2 && it.snoozed.isEmpty() && wakeAt == null }.new.first().subject)

        // A message that waits, for longer and then no more.
        fun write(subject: String) {
            model.compose()
            model.until("writing") { model.composing != null }
            model.write { it.copy(to = "bob@example.org", subject = subject) }
        }
        write("Later")
        model.send(far)
        val waiting = model.until("scheduled") { it.drafts.singleOrNull()?.sendAt != null && model.composing == null && it.toast is Toast.Scheduled }.drafts.single()
        assertTrue(waiting.sendAt!! in far - 5000..far + 5000 && wakeAt == waiting.sendAt)
        assertTrue(!mail.sendWaiting()) // nothing to do soon
        val other = soon(7200)
        model.reschedule(waiting, other)
        model.until("put off") { it.drafts.single().sendAt == other && wakeAt == other }
        model.reschedule(waiting, null)
        model.until("sent") { it.drafts.isEmpty() && wakeAt == null }
        model.reschedule(waiting, other)
        model.until("too late") { it.toast is Toast.AlreadySent }

        // Another app deletes it on the server. The user has to hear that it does not go out.
        write("Elsewhere")
        model.closeDraft()
        model.openDraft(model.until("on the server") { it.drafts.singleOrNull()?.onServer == true }.drafts.single().id)
        model.until("open") { model.composing != null }
        model.send(far)
        model.until("scheduled again") { it.drafts.singleOrNull()?.sendAt != null }
        notifier.update()
        assertTrue(shown().keys.none { it.orEmpty().endsWith("not sent") })
        deleteAllMail()
        while (mail.sync(bob)) Unit
        notifier.update()
        assertTrue("${shown()}", "1 message was not sent" in shown())
        manager.cancelAll()
        notifier.update()
        assertTrue("1 message was not sent" !in shown()) // told once
        val stopped = mail.drafts().single()
        assertEquals(listOf(null, false), listOf(stopped.sendAt, stopped.waiting))
    }

    @Test fun notifiesOfNewMail() {
        assumeTrue(server.isNotEmpty())
        deleteAllMail()
        val context = ApplicationProvider.getApplicationContext<Application>()
        val manager = context.getSystemService(NotificationManager::class.java)
        val mail = Mail.open(folder.root.resolve("mail.db").path, Memory())
        val login = signIn("bob@example.org", findServer("", server), "bob@example.org", "hauspost-bob-pw")
        val bob = mail.addAccount(login, account(), "Work", 1u, true)
        receive("old")
        while (mail.sync(bob)) Unit

        val notifier = Notifier(context, mail)
        fun shown() = manager.activeNotifications.filter { "/" in it.tag }.associate { it.notification.extras.getString("android.text") to it }
        fun until(what: String, condition: () -> Boolean) {
            val end = System.nanoTime() + 20_000_000_000
            while (!condition()) {
                check(System.nanoTime() < end) { "Waited for: $what. Shown: ${shown().keys}" }
                Thread.sleep(20)
            }
        }
        val scope = CoroutineScope(Dispatchers.IO)
        val watch = Watch({ mail }, scope, { null }, { accounts -> accounts.forEach { while (mail.sync(it)) Unit }; notifier.update() })
        notifier.update()
        assertTrue(shown().isEmpty())
        watch.start()
        Thread.sleep(1000)

        receive("One")
        receive("Two")
        // Their group comes after them.
        fun group() = manager.activeNotifications.find { it.tag == "$bob" }?.notification?.extras?.getString("android.title")
        until("both") { shown().keys == setOf("One", "Two") && group() == "2 new messages" }
        val one = shown().getValue("One")
        assertEquals("Nora", one.notification.extras.getString("android.title"))
        assertEquals("One\nText of One", one.notification.extras.getCharSequence("android.bigText").toString())
        assertEquals(Notifier.channel(bob), one.notification.channelId)
        assertEquals(listOf("Archive", "Mark as read"), one.notification.actions.map { it.title })
        assertEquals("Work", manager.getNotificationChannel(Notifier.channel(bob)).name)

        // The buttons, which find the conversation by the link.
        val (account, thread) = Notifier.conversation(shadowOf(one.notification.actions[0].actionIntent).savedIntent.data)!!
        notifier.archive(account, thread)
        assertEquals(setOf("Two"), shown().keys)
        while (mail.sync(bob)) Unit
        notifier.update()
        assertEquals(setOf("Two"), shown().keys)

        // Mail of the other groups stays quiet, unless the user wants to hear of it.
        receive("Parcel", "parcel@example.net", automatic)
        receive("Spring", "garden@example.net", advertising)
        until("arrived in their groups") { mail.newCountIn(listOf(bob), Category.UPDATES) == 1u && mail.newCountIn(listOf(bob), Category.PROMOTIONS) == 1u }
        Thread.sleep(300)
        assertEquals(setOf("Two"), shown().keys)
        Delivery.setOnlyPrimary(context, false)
        receive("Statement", "bank@example.net", automatic)
        until("statement") { "Statement" in shown().keys }
        Delivery.setOnlyPrimary(context, true)
        notifier.update()
        assertEquals(setOf("Two"), shown().keys)

        // Read on another device.
        jmap("""["Email/query",{"accountId":"${account()}","filter":{"subject":"Two"}},"0"]""").let { answer ->
            val id = org.json.JSONObject(answer).getJSONArray("methodResponses").getJSONArray(0).getJSONObject(1).getJSONArray("ids").getString(0)
            jmap("""["Email/set",{"accountId":"${account()}","update":{"$id":{"keywords/${'$'}seen":true}}},"0"]""")
        }
        until("gone") { manager.activeNotifications.isEmpty() }

        // Nothing while the app is open, nor afterwards for what came in the meantime.
        notifier.setVisible(true)
        receive("Seen on screen")
        until("arrived") { mail.inbox(emptyList(), false, 0u, 9u).any { it.subject == "Seen on screen" } }
        Thread.sleep(300)
        notifier.setVisible(false)
        assertTrue(shown().isEmpty())
        Delivery.choose(context, Delivery.Off)
        receive("Quiet")
        until("arrived too") { mail.inbox(emptyList(), false, 0u, 9u).any { it.subject == "Quiet" } }
        Thread.sleep(300)
        assertTrue(shown().isEmpty())

        mail.removeAccount(bob)
        notifier.update()
        assertEquals(null, manager.getNotificationChannel(Notifier.channel(bob)))
        watch.stop()
        scope.cancel()
    }

    private fun account(user: String = "bob"): String {
        val call = URI("$server/jmap/session").toURL().openConnection() as HttpURLConnection
        call.setRequestProperty("Authorization", "Basic " + Base64.getEncoder().encodeToString("$user@example.org:hauspost-$user-pw".toByteArray()))
        return org.json.JSONObject(call.inputStream.reader().readText()).getJSONObject("accounts").keys().next()
    }
}
