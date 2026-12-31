package dev.hadenfeldt.hauspost

import dev.hadenfeldt.hauspost.ui.AppearanceScreen
import dev.hadenfeldt.hauspost.ui.danger
import dev.hadenfeldt.hauspost.ui.paletteOf
import androidx.compose.ui.graphics.toArgb
import dev.hadenfeldt.hauspost.ui.Places
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.hasStateDescription
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.runtime.saveable.SaverScope
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTextInputSelection
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.test.swipeRight
import com.github.takahirom.roborazzi.captureRoboImage
import dev.hadenfeldt.hauspost.ui.AddAccountScreen
import dev.hadenfeldt.hauspost.ui.ComposeScreen
import dev.hadenfeldt.hauspost.ui.ConversationScreen
import dev.hadenfeldt.hauspost.ui.DraftsScreen
import dev.hadenfeldt.hauspost.ui.Drawer
import dev.hadenfeldt.hauspost.ui.GroupScreen
import dev.hadenfeldt.hauspost.ui.HauspostTheme
import dev.hadenfeldt.hauspost.ui.InboxScreen
import dev.hadenfeldt.hauspost.ui.InboxSettingsScreen
import dev.hadenfeldt.hauspost.ui.LocalPalette
import dev.hadenfeldt.hauspost.ui.LogScreen
import dev.hadenfeldt.hauspost.ui.NotificationsScreen
import dev.hadenfeldt.hauspost.ui.PeekCard
import dev.hadenfeldt.hauspost.ui.ReplyBarHeight
import dev.hadenfeldt.hauspost.ui.SettingsScreen
import dev.hadenfeldt.hauspost.ui.AccountScreen
import dev.hadenfeldt.hauspost.ui.SearchScreen
import dev.hadenfeldt.hauspost.ui.FolderScreen
import dev.hadenfeldt.hauspost.ui.MoveDialog
import dev.hadenfeldt.hauspost.ui.targets
import dev.hadenfeldt.hauspost.ui.SnoozedScreen
import dev.hadenfeldt.hauspost.ui.ToastBar
import dev.hadenfeldt.hauspost.ui.WhenDialog
import dev.hadenfeldt.hauspost.ui.dueTime
import dev.hadenfeldt.hauspost.ui.timesToChoose
import androidx.compose.ui.graphics.luminance
import dev.hadenfeldt.hauspost.ui.soft
import dev.hadenfeldt.hauspost.ui.blackened
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.hauspost.Account
import uniffi.hauspost.Attachment
import uniffi.hauspost.Category
import uniffi.hauspost.Draft
import uniffi.hauspost.DraftFile
import uniffi.hauspost.FoundAccount
import uniffi.hauspost.Folder
import uniffi.hauspost.Found
import uniffi.hauspost.InboxRow
import uniffi.hauspost.MailException
import uniffi.hauspost.Message
import uniffi.hauspost.NoHandle
import uniffi.hauspost.OwnFolder
import uniffi.hauspost.Sender
import uniffi.hauspost.Span
import uniffi.hauspost.Style
import uniffi.hauspost.Snoozed
import uniffi.hauspost.Sorting
import uniffi.hauspost.Undo
import uniffi.hauspost.Unsubscribe
import androidx.compose.ui.test.assertIsSelected
import androidx.test.core.app.ApplicationProvider
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.click
import androidx.compose.ui.test.swipe
import uniffi.hauspost.Answer
import uniffi.hauspost.Invitation
import uniffi.hauspost.Purpose
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneId

/** Draws every screen with the mail from the design. Pictures land in `app/build/screens`. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36], application = android.app.Application::class, qualifiers = "w390dp-h844dp-xhdpi")
class ScreensTest {
    @get:Rule val compose = createComposeRule()

    private val home = Account(1, "Home", "alex@hollis.example", true, 0u, true)
    private val studio = Account(2, "Studio", "alex@northlight.example", true, 1u, true)
    private val team = Account(3, "Team", "hello@northlight.example", false, 2u, true)

    private fun at(time: String, daysAgo: Long = 0) =
        LocalDate.now().minusDays(daysAgo).atTime(LocalTime.parse(time)).atZone(ZoneId.systemDefault()).toEpochSecond()

    private fun row(a: Account, from: String, subject: String, preview: String, time: Long, clip: Boolean = false, n: Int = 1, spam: Boolean = false) =
        InboxRow(a.id, subject, from, from.lowercase().replace(' ', '.') + "@mail.example", subject, preview, time, false, clip, n.toUInt(), spam)

    private val new = listOf(
        row(home, "Nora Lindqvist", "Cabin keys for the weekend", "The spare set is in the blue tin on the porch shelf. The front lock sticks.", at("09:42"), n = 2),
        row(team, "Petra Vance", "Invoice 2041 shows the old address", "Our office moved in November and the invoice still has the previous street.", at("09:18")),
        row(studio, "Ines Okafor", "Can we move Thursday’s review?", "Something has come up on Thursday afternoon. Would Friday work?", at("17:20", 1)),
    )
    private val seen = listOf(
        row(studio, "Tomás Rey", "Revised floor plan, second pass", "", at("08:55"), clip = true),
        row(home, "Harbour Library", "Two holds are ready to collect", "", at("08:30")),
        row(studio, "Backup server", "Nightly backup finished", "", at("06:00")),
        row(home, "Dad", "Photos from the allotment", "", at("15:04", 1)),
        row(team, "Lars Behn", "Access for the new volunteers", "", at("11:37", 1)),
    )
    private val inbox = UiState(
        ready = true, accounts = listOf(home, studio, team), new = new, seen = seen,
        counts = mapOf(null to 3, 1L to 1, 2L to 1, 3L to 1), checked = at("09:41"),
        groupSenders = mapOf(Category.UPDATES to listOf("Parcel Post", "Northlight Bank"), Category.PROMOTIONS to listOf("Oat & Barrel", "Fjord Bikes", "Lumen")),
        senders = listOf(Sender(1, "a", home.username), Sender(2, "a", studio.username), Sender(3, "a", team.username)),
    )
    private val folders = listOf(
        OwnFolder(1, "a", "Allotment", 0u), OwnFolder(1, "b", "Travel", 0u), OwnFolder(1, "c", "Norway", 1u), OwnFolder(1, "d", "Cabin", 2u),
        OwnFolder(2, "e", "Archive / 2024", 0u), OwnFolder(2, "f", "Contracts and agreements with the landlord and the neighbours", 0u),
    )
    private val conversation = OpenConversation(
        1, "t", "Cabin keys for the weekend", loading = false,
        messages = listOf(
            Message("1", "Alex", home.username, true, "Nora Lindqvist", false, false, "", "Could we borrow the cabin from Friday to Sunday?", at("10:00", 3), true, "Could we borrow the cabin?", null),
            Message(
                "2", "Nora Lindqvist", "nora@lindqvist.example", false, "Alex, Per Dahl", true, false, "", "", at("09:42"), true,
                "The spare set is in the blue tin on the porch shelf. The front lock sticks when it is cold, so lift the handle as you turn.\r\n\r\n" +
                    "Here is the way: https://example.org/map.\r\n\r\nNora", null,
            ),
        ),
    )

    private fun show(name: String, dark: Boolean = true, content: @Composable () -> Unit) {
        compose.setContent {
            HauspostTheme(dark) { Box(Modifier.fillMaxSize().background(LocalPalette.current.background)) { content() } }
        }
        compose.onRoot().captureRoboImage("build/screens/$name.png")
    }

    @Composable
    private fun Inbox(state: UiState, onOpen: (InboxRow) -> Unit = {}, onSwipe: (InboxRow, Swipe, Boolean) -> Unit = { _, _, _ -> }, onCompose: () -> Unit = {}) =
        InboxScreen(state, {}, {}, {}, {}, onOpen, onSwipe, {}, {}, onCompose, {})

    /** Words have to be legible in every theme, wherever they stand. */
    @Test fun everyThemeIsLegible() {
        fun light(c: androidx.compose.ui.graphics.Color) = androidx.compose.ui.graphics.Color(c.red, c.green, c.blue).luminance()
        fun contrast(a: androidx.compose.ui.graphics.Color, b: androidx.compose.ui.graphics.Color) = listOf(light(a), light(b)).let { (it.max() + .05f) / (it.min() + .05f) }
        val poor = mutableListOf<String>()
        for (theme in Theme.entries) for (brightness in listOf(Brightness.Light, Brightness.Dark)) for (black in setOf(false, brightness == Brightness.Dark)) {
            val dark = brightness == Brightness.Dark
            val p = dev.hadenfeldt.hauspost.ui.paletteOf(theme, dark, ApplicationProvider.getApplicationContext()).let { if (black) it.blackened() else it }
            fun check(what: String, on: String, ink: androidx.compose.ui.graphics.Color, ground: androidx.compose.ui.graphics.Color) {
                val found = contrast(ink, ground)
                if (found < 4.5f) poor += "$theme dark=$dark black=$black: $what on $on %.2f".format(found)
            }
            for ((on, ground) in listOf("background" to p.background, "raised" to p.raised)) {
                check("ink", on, p.ink, ground); check("faint", on, p.faint, ground); check("accent", on, p.accent, ground)
                p.accounts.forEachIndexed { i, color -> check("account $i", on, color, ground) }
            }
            check("faint", "well", p.faint, p.well); check("ink", "thumb", p.ink, p.thumb); check("soft", "thumb", p.soft, p.thumb); check("faint", "button", p.faint, p.button)
            check("ink", "selected", p.ink, p.selected); check("onAccent", "accent", p.onAccent, p.accent)
        }
        assertEquals("", poor.joinToString("\n"))
    }

    /** The mail grows out of its row, and goes back to where that is by then. */
    @Test fun openingGrowsOutOfTheRow() {
        var open by mutableStateOf<OpenConversation?>(null)
        var archived = 0
        compose.mainClock.autoAdvance = false
        compose.setContent {
            HauspostTheme(true) {
                Box(Modifier.fillMaxSize().background(LocalPalette.current.background)) {
                    dev.hadenfeldt.hauspost.ui.Pages(open) { shown ->
                        if (shown == null) Inbox(if (open == null) inbox else inbox.copy(new = new.drop(1), seen = listOf(new[0]) + seen))
                        else ConversationScreen(shown, home, onBack = {}, onReply = {}, onSpam = {}, onNotSpam = {}, onArchive = { archived++ }, onDelete = {}, onSort = {})
                    }
                }
            }
        }
        compose.mainClock.advanceTimeBy(500)
        open = conversation.copy(thread = new[0].thread)
        compose.mainClock.advanceTimeBy(32)
        for (step in 1..3) {
            compose.mainClock.advanceTimeBy(80)
            compose.onRoot().captureRoboImage("build/screens/opening-$step.png")
        }
        compose.mainClock.advanceTimeBy(500)
        compose.onNodeWithText("Inbox").assertDoesNotExist()
        compose.onNodeWithText("Reply").assertIsDisplayed()
        val archive = compose.onNodeWithContentDescription("Archive").fetchSemanticsNode().boundsInRoot.center
        compose.onRoot().performTouchInput { click(archive) }
        assertEquals(1, archived)
        compose.runOnUiThread { open = null; androidx.compose.runtime.snapshots.Snapshot.sendApplyNotifications() }
        compose.mainClock.advanceTimeBy(32)
        compose.onNodeWithText("Reply").assertDoesNotExist()
        // A second tap does not reach the mail that is leaving.
        compose.onRoot().performTouchInput { click(archive) }
        assertEquals(1, archived)
        for (step in 1..3) {
            compose.mainClock.advanceTimeBy(90)
            compose.onRoot().captureRoboImage("build/screens/closing-$step.png")
        }
        // Only the list can be read out, even while the mail is still in sight.
        compose.onNodeWithText("Reply").assertDoesNotExist()
        compose.mainClock.advanceTimeBy(500)
        compose.onNodeWithText("Inbox").assertIsDisplayed()
    }

    @Test fun inboxDark() = show("inbox-dark") { Inbox(inbox) }

    /** A drawn face, in place of a photo. */
    private val face = android.graphics.Bitmap.createBitmap(96, 96, android.graphics.Bitmap.Config.ARGB_8888).also {
        val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
        android.graphics.Canvas(it).apply {
            drawColor(0xff7a9e87.toInt())
            drawOval(12f, 62f, 84f, 130f, paint.apply { color = 0xff35506b.toInt() })
            drawCircle(48f, 42f, 21f, paint.apply { color = 0xffe8bf9f.toInt() })
            drawArc(26f, 14f, 70f, 58f, 180f, 180f, true, paint.apply { color = 0xff4a3326.toInt() })
        }
    }
    private val contacts = Contacts(
        listOf(
            Contact("Nora", "Nora.Lindqvist@mail.example", "nora"), Contact("Nora", "nora@lindqvist.example", "nora"),
            Contact("Noah Berg", "noah@berg.example"), Contact("The Prize", "prize.office@mail.example", "nora"),
        ),
    ) { face.takeIf { _ -> it == "nora" } }

    @Composable
    private fun WithContacts(content: @Composable () -> Unit) {
        contacts.all.forEach(contacts::photo)
        androidx.compose.runtime.CompositionLocalProvider(dev.hadenfeldt.hauspost.ui.LocalContacts provides contacts, content)
    }

    @Test fun inboxWithContacts() = show("inbox-contacts-dark") { WithContacts { Inbox(inbox.copy(new = new + prize)) } }

    @Test fun inboxWithContactsLight() = show("inbox-contacts-light", dark = false) { WithContacts { Inbox(inbox) } }

    @Test fun conversationWithContact() = show("conversation-contacts-dark") {
        WithContacts { ConversationScreen(conversation, home, {}, {}, {}, {}, {}, {}, {}) }
    }

    @Test fun writingWithContacts() = show("compose-contacts-dark") {
        WithContacts { Compose(Composing(reply.copy(to = "", subject = "", body = "", quoteIntro = "", quote = ""), untouched = true, people = listOf("Nora <nora@lindqvist.example>", "Noah Berg <noah@berg.example>", "Norbert <norbert@x.example>"))) }
    }

    @Test fun writingOffersContacts() {
        var asked = 0
        show("compose-offers-contacts") {
            ComposeScreen(Composing(reply.copy(to = "", subject = "", body = "", quoteIntro = "", quote = ""), untouched = true), inbox.accounts, inbox.senders, {}, {}, {}, {}, {}, { asked++ })
        }
        compose.onNodeWithText("Suggest people from my contacts").performClick()
        assertEquals(1, asked)
    }

    @Test fun whatMayBeSpamGetsNoContactName() {
        compose.setContent { HauspostTheme { WithContacts { Inbox(inbox.copy(new = listOf(prize), seen = listOf(prize.copy(thread = "old")))) } } }
        compose.onNodeWithText("The Prize", substring = true).assertDoesNotExist()
        compose.onNodeWithText("Dad", substring = true).assertDoesNotExist()
    }

    @Test fun severalAccountsTogether() {
        var tabs by mutableStateOf(emptySet<Long>())
        compose.setContent {
            HauspostTheme(true) {
                InboxScreen(
                    inbox.copy(tabs = tabs, new = new.filter { tabs.isEmpty() || it.account in tabs }), {}, { tabs = setOfNotNull(it) }, {}, {}, {}, { _, _, _ -> }, {}, {}, {}, {},
                    onToggle = { tabs = if (it in tabs) tabs - it else tabs + it },
                )
            }
        }
        fun tab(name: String) = compose.onNode(androidx.compose.ui.test.hasText(name) and androidx.compose.ui.test.SemanticsMatcher.keyIsDefined(androidx.compose.ui.semantics.SemanticsProperties.Selected))
        tab("Home").performTouchInput { longClick() }
        tab("Team").performTouchInput { longClick() }
        compose.waitForIdle()
        assertEquals(setOf(1L, 3L), tabs)
        compose.onRoot().captureRoboImage("build/screens/inbox-two-accounts.png")
        tab("Home").performTouchInput { longClick() }
        compose.waitForIdle()
        assertEquals(setOf(3L), tabs)
        tab("Studio").performClick()
        compose.waitForIdle()
        assertEquals(setOf(2L), tabs)
    }

    @Test fun inboxLight() = show("inbox-light", dark = false) { Inbox(inbox) }

    private val updates = listOf(
        row(home, "Parcel Post", "Your parcel arrives today", "Between 13:00 and 15:00. You can still choose another day.", at("09:30")),
        row(studio, "Northlight Bank", "Your statement for November", "It is ready in your online mailbox.", at("07:12")),
        row(home, "Allotment list", "[garden] Water is off from Monday", "Please empty the pipes in the shed before the first frost.", at("18:03", 1), n = 3),
    )
    private val sorted = inbox.copy(groups = mapOf(Category.UPDATES to 3, Category.PROMOTIONS to 12), group = Category.UPDATES, grouped = updates)

    @Test fun groupsDark() = show("groups-dark") { Inbox(sorted) }

    @Test fun groupsLight() = show("groups-light", dark = false) { Inbox(sorted) }

    @Test fun onlyGroupsNew() = show("groups-nothing-in-primary") { Inbox(sorted.copy(new = emptyList(), seen = emptyList(), counts = emptyMap())) }

    @Composable
    private fun Group(did: (String) -> Unit = {}) = GroupScreen(
        sorted, Category.UPDATES, {}, { did("open ${it.sender}") }, { row, swipe, seen -> did("$swipe ${row.sender} $seen") }, { did("read") }, { did("archive") },
    )

    @Test fun groupDark() = show("group-updates-dark") { Group() }

    @Test fun groupLight() = show("group-updates-light", dark = false) {
        Group()
        Box(Modifier.fillMaxSize()) { ToastBar(Toast.Moved(Move.Archived, Undo(NoHandle), 12), {}, {}, Modifier.align(Alignment.BottomCenter)) }
    }

    @Test
    @Config(qualifiers = "w390dp-h844dp-xhdpi", fontScale = 1.6f)
    fun groupWithLargeText() = show("group-updates-large-text") { Group() }

    @Test fun groupActions() {
        val did = mutableListOf<String>()
        compose.setContent { HauspostTheme { Group { did += it } } }
        compose.onNodeWithText("Parcel", substring = true).performTouchInput { swipeRight() }
        compose.onNodeWithText("Northlight", substring = true).performClick()
        compose.onNodeWithText("Mark all read").performClick()
        compose.onNodeWithText("Archive all").performClick()
        compose.waitForIdle()
        assertEquals(listOf("Archive Parcel Post false", "open Northlight Bank", "read", "archive"), did)
    }

    @Test fun groupLinesOpenTheGroup() {
        var opened: Category? = null
        compose.setContent { HauspostTheme { InboxScreen(sorted, {}, {}, {}, {}, {}, { _, _, _ -> }, {}, { opened = it }, {}, {}) } }
        compose.onNodeWithText("Promotions").performClick()
        assertEquals(Category.PROMOTIONS, opened)
    }

    private val parcel = conversation.copy(
        subject = "Your parcel arrives today", sorting = Sorting(Category.UPDATES, "service@parcel.example", null),
        messages = listOf(conversation.messages.last().copy(sender = "Parcel Post", address = "service@parcel.example", text = "Between 13:00 and 15:00.", toOthers = false)),
    )

    @Test fun sortedConversation() = show("conversation-sorted-dark") { ConversationScreen(parcel, home, {}, {}, {}, {}, {}, {}, {}) }

    @Test fun sortedConversationLight() = show("conversation-sorted-light", dark = false) { ConversationScreen(parcel, home, {}, {}, {}, {}, {}, {}, {}) }

    @Test fun choosingAGroupForASender() {
        val chosen = mutableListOf<Category?>()
        compose.setContent { HauspostTheme(true) { ConversationScreen(parcel, home, {}, {}, {}, {}, {}, {}, { chosen += it }) } }
        compose.onNodeWithText("Updates").performClick()
        compose.onNode(isDialog()).captureRoboImage("build/screens/sorting-choice-dark.png")
        compose.onNodeWithText("Primary").performClick()
        compose.onNodeWithText("Updates").performClick()
        compose.onNodeWithText("Decide automatically").performClick()
        assertEquals(listOf(Category.PRIMARY, null), chosen)
    }

    private val halves = sorted.copy(halves = Halves(3, 6), seen = seen.take(2), seenRest = seen.drop(2), priority = PriorityState(1, 1), group = null)

    @Test fun priorityDark() = show("priority-dark") { Inbox(halves) }

    @Test fun priorityLight() = show("priority-light", dark = false) { WithContacts { Inbox(halves) } }

    @Test fun otherDark() = show("other-dark") { Inbox(halves.copy(rest = updates, other = true, priority = PriorityState(1, 1, sorting = true))) }

    @Test fun nothingInPriority() = show("priority-nothing") { Inbox(halves.copy(new = emptyList(), halves = Halves(0, 6), counts = emptyMap())) }

    @Test fun priorityEmpty() = show("priority-empty") { Inbox(halves.copy(new = emptyList(), seen = emptyList(), groups = emptyMap(), halves = Halves(0, 6), counts = emptyMap())) }

    @Test
    @Config(qualifiers = "w390dp-h844dp-xhdpi", fontScale = 1.6f)
    fun priorityWithLargeText() = show("priority-large-text") { Inbox(halves) }

    @Test fun switchingToOtherAndPeeking() {
        val did = mutableListOf<String>()
        compose.setContent {
            HauspostTheme { InboxScreen(halves, {}, {}, {}, {}, { did += "open" }, { _, _, _ -> }, {}, {}, {}, {}, onOther = { did += "other $it" }, onPeek = { row, seen -> did += "peek ${row.sender} $seen" }) }
        }
        compose.onNodeWithText("Other").performClick()
        compose.onNodeWithText("Nora", substring = true).performTouchInput { longClick() }
        compose.onNodeWithText("Tomás", substring = true).performTouchInput { longClick() }
        compose.waitForIdle()
        assertEquals(listOf("other true", "peek Nora Lindqvist false", "peek Tomás Rey true"), did)
    }

    @Composable
    private fun Peeking(peek: Peek, did: (String) -> Unit = {}) {
        Inbox(halves)
        PeekCard(peek, home, { did("close") }, { did("open") }, { did("reply") }, { did("archive") }, { did("read") }, { did("priority $it") }, { did("snooze") })
    }

    private val peek = Peek(new[0], seen = false, message = conversation.messages.last(), loading = false, priority = true)

    private fun card(name: String, dark: Boolean = true, peek: Peek) {
        compose.setContent { HauspostTheme(dark) { Peeking(peek) } }
        compose.onNode(isDialog()).captureRoboImage("build/screens/$name.png")
    }

    @Test fun peekDark() = card("peek-dark", peek = peek)

    @Test fun peekLight() = card("peek-light", dark = false, peek.copy(seen = true, priority = null))

    @Test
    @Config(qualifiers = "w390dp-h844dp-xhdpi", fontScale = 1.6f)
    fun peekWithLargeText() = card("peek-large-text", peek = peek.copy(message = peek.message!!.copy(text = "A long line about the cabin. ".repeat(80))))

    @Test fun peekLoading() = card("peek-loading", peek = peek.copy(message = null, loading = true))

    @Test fun peekKeepsItsSizeWhileLoading() {
        var now by mutableStateOf(peek.copy(message = null, loading = true, priority = null))
        compose.setContent { HauspostTheme { Peeking(now) } }
        fun place() = compose.onNode(isDialog()).fetchSemanticsNode().size to compose.onNodeWithContentDescription("Archive").getUnclippedBoundsInRoot().top
        val before = place()
        for (next in listOf(peek.copy(message = peek.message!!.copy(loaded = false), loading = true), peek, peek.copy(message = peek.message!!.copy(text = "Long. ".repeat(900))))) {
            now = next
            compose.waitForIdle()
            assertEquals(before, place())
        }
    }

    @Test fun peekActions() {
        val did = mutableListOf<String>()
        compose.setContent { HauspostTheme { Peeking(peek) { did += it } } }
        for (action in listOf("Open", "Reply", "Archive", "Read", "Move to Other")) compose.onNodeWithContentDescription(action).performClick()
        assertEquals(listOf("open", "reply", "archive", "read", "priority false"), did)
    }

    private fun newsletter(way: Unsubscribe, state: Unsubscribing? = null) = parcel.copy(
        subject = "Our spring", priority = false, unsubscribing = state?.let { mapOf("2" to it) }.orEmpty(),
        messages = parcel.messages.map { it.copy(sender = "Allotment Shop", address = "news@shop.example", unsubscribe = way) },
    )
    private val request = Unsubscribe.Ask("lists.shop.example", "https://lists.shop.example/u")

    @Test fun newsletterDark() = show("conversation-newsletter-dark") { ConversationScreen(newsletter(request), home, {}, {}, {}, {}, {}, {}, {}) }

    @Test fun unsubscribedLight() = show("conversation-unsubscribed-light", dark = false) {
        ConversationScreen(newsletter(request, Unsubscribing.Asked), home, {}, {}, {}, {}, {}, {}, {})
    }

    @Test fun unsubscribingFailed() = show("conversation-unsubscribe-failed") {
        ConversationScreen(newsletter(request, Unsubscribing.Failed), home, {}, {}, {}, {}, {}, {}, {})
    }

    private val walk = Invitation(
        Purpose.REQUEST, "Walk to the Winterfeldt market", "Nollendorfplatz, by the fountain", "Bring a bag", 1799136000000, 1799141400000, false, "",
        "Nora Lindqvist", false, 3u, null, true, false,
    )

    private fun invited(event: Invitation, state: AnswerState? = null) = parcel.copy(
        subject = event.title, sorting = null, answering = if (state == null) emptyMap() else mapOf("2" to state),
        messages = parcel.messages.map {
            it.copy(
                sender = "Nora Lindqvist", address = "nora@example.net", text = "Shall we go together on Tuesday?", invitation = event,
                attachments = listOf(Attachment("", "text/calendar", 900u), Attachment("map.pdf", "application/pdf", 90000u), Attachment("invite.ics", "application/ics", 900u)),
            )
        },
    )

    @Test fun invitation() = show("invitation-dark") { ConversationScreen(invited(walk), home, {}, {}, {}, {}, {}, {}, {}) }

    @Test fun invitationAnswered() = show("invitation-answered-light", dark = false) {
        ConversationScreen(invited(walk.copy(answer = Answer.YES, rule = "FREQ=WEEKLY;BYDAY=TU", organizer = "Allotment Office"), AnswerState.Failed), home, {}, {}, {}, {}, {}, {}, {})
    }

    @Test fun invitationCancelled() = show("invitation-cancelled-dark") {
        ConversationScreen(invited(walk.copy(purpose = Purpose.CANCELLED, canAnswer = false, allDay = true, start = 1799107200000, end = 1799280000000)), home, {}, {}, {}, {}, {}, {}, {})
    }

    @Test fun invitationAnswer() = show("invitation-answer-light", dark = false) {
        ConversationScreen(invited(walk.copy(purpose = Purpose.ANSWER, canAnswer = false, answer = Answer.MAYBE)), home, {}, {}, {}, {}, {}, {}, {})
    }

    @Test fun answeringAnInvitation() {
        val did = mutableListOf<String>()
        var event by mutableStateOf(walk)
        compose.setContent {
            HauspostTheme(true) { ConversationScreen(invited(event), home, {}, {}, {}, {}, {}, {}, {}, onFile = { _, index, file -> did += "$index ${file.name}" }, onAnswer = { message, answer -> did += "$message $answer"; event = event.copy(answer = answer) }) }
        }
        compose.onNodeWithText("Yes").performClick()
        compose.onNodeWithText("Yes").assertIsSelected().performClick() // not sent again
        compose.onNodeWithText("No").performClick()
        // The other files keep their places.
        compose.onNodeWithText("map.pdf").performClick()
        compose.onAllNodesWithText("invite.ics").assertCountEquals(0)
        assertEquals(listOf("2 YES", "2 NO", "1 map.pdf"), did)
        compose.onNodeWithText("Add to calendar").performClick()
        val intent = org.robolectric.Shadows.shadowOf(ApplicationProvider.getApplicationContext<android.app.Application>()).nextStartedActivity
        assertEquals(android.content.Intent.ACTION_INSERT, intent.action)
        assertEquals(walk.start, intent.getLongExtra(android.provider.CalendarContract.EXTRA_EVENT_BEGIN_TIME, 0))
        assertEquals(walk.title, intent.getStringExtra(android.provider.CalendarContract.Events.TITLE))
    }

    @Test fun unsubscribingAsksFirst() {
        val did = mutableListOf<String>()
        compose.setContent {
            HauspostTheme(true) { ConversationScreen(newsletter(request), home, {}, {}, {}, {}, {}, {}, {}, onPriority = { did += "priority $it" }, onUnsubscribe = { did += "unsubscribe $it" }) }
        }
        compose.onNodeWithText("Move to Priority").performClick()
        compose.onNodeWithText("Unsubscribe").performClick()
        compose.onNode(isDialog()).captureRoboImage("build/screens/unsubscribe-dialog.png")
        assertEquals(listOf("priority true"), did)
        compose.onNode(androidx.compose.ui.test.hasText("Unsubscribe") and androidx.compose.ui.test.hasAnyAncestor(isDialog())).performClick()
        assertEquals(listOf("priority true", "unsubscribe 2"), did)
    }

    @Test fun nothingNewSinceYesterday() {
        compose.setContent { HauspostTheme { Inbox(halves.copy(new = emptyList(), checked = System.currentTimeMillis() / 1000 - 86_400)) } }
        compose.onNodeWithText("Last checked: Yesterday", substring = true).assertIsDisplayed()
    }

    @Test fun nothingNew() = show("nothing-new") {
        val toast = Toast.Moved(Move.Archived, Undo(NoHandle))
        Inbox(inbox.copy(new = emptyList(), counts = emptyMap(), problems = mapOf(1L to MailException.Offline("x")), toast = toast))
        Box(Modifier.fillMaxSize()) { ToastBar(toast, {}, {}, Modifier.align(Alignment.BottomCenter)) }
    }

    @Test
    @Config(qualifiers = "w390dp-h844dp-xhdpi", fontScale = 1.6f)
    fun inboxWithLargeText() = show("inbox-large-text") { Inbox(inbox) }

    @Test fun conversationDark() = show("conversation-dark") { ConversationScreen(conversation, home, {}, {}, {}, {}, {}, {}, {}) }

    @Test fun conversationLight() = show("conversation-light", dark = false) { ConversationScreen(conversation, home, {}, {}, {}, {}, {}, {}, {}) }

    @Test fun drawer() = show("drawer") { Drawer(3, 2, inbox.accounts, folders, {}, {}, {}, {}, {}) }

    private val monday = java.time.ZonedDateTime.of(2030, 1, 7, 9, 41, 0, 0, ZoneId.systemDefault())
    private fun later(days: Long) = LocalDate.now().plusDays(days).atTime(8, 0).atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()
    private val snoozed = inbox.copy(snoozed = listOf(Snoozed(new[1], false, later(1)), Snoozed(seen[0], true, later(40))))

    @Test fun snoozedDark() = show("snoozed-dark") { SnoozedScreen(snoozed, {}, {}, { _, _ -> }) }

    @Test fun snoozedLight() = show("snoozed-light", dark = false) {
        SnoozedScreen(snoozed, {}, {}, { _, _ -> })
        Box(Modifier.fillMaxSize()) { ToastBar(Toast.Snoozed(1, "t", later(1), null), {}, {}, Modifier.align(Alignment.BottomCenter)) }
    }

    @Test fun snoozedConversation() = show("conversation-snoozed") { ConversationScreen(conversation.copy(snoozedUntil = later(1)), home, {}, {}, {}, {}, {}, {}, {}) }

    @Test fun drawerWithSnoozed() = show("drawer-snoozed") { Drawer(3, 2, inbox.accounts, folders, {}, {}, {}, {}, {}, snoozedCount = 2) }

    @Test fun choosingATime() {
        val chosen = mutableListOf<Long?>()
        compose.setContent { HauspostTheme(true) { WhenDialog(R.string.snooze_until, {}, R.string.put_back to { chosen += null }, monday) { chosen += it } } }
        compose.waitForIdle()
        compose.onNode(isDialog()).captureRoboImage("build/screens/when-dark.png")
        compose.onNodeWithText("Put back now").performClick()
        compose.onNodeWithText("Tomorrow morning").performClick()
        compose.onNodeWithText("Later today").performClick()
        assertEquals(listOf(null, monday.plusDays(1).withHour(8).withMinute(0).toInstant().toEpochMilli(), monday.withHour(12).withMinute(0).toInstant().toEpochMilli()), chosen)
        compose.onNodeWithText("Pick a day and time").performClick()
        compose.waitForIdle()
        compose.onNode(isDialog()).captureRoboImage("build/screens/when-day.png")
        compose.onNodeWithText("Continue").performClick()
        compose.waitForIdle()
        compose.onNode(isDialog()).captureRoboImage("build/screens/when-time.png")
        compose.onNodeWithContentDescription("Type the time").performClick()
        compose.waitForIdle()
        compose.onNode(isDialog()).captureRoboImage("build/screens/when-time-typed.png")
        compose.onNodeWithContentDescription("Choose on a clock").performClick()
        compose.onNodeWithText("OK").performClick()
        assertEquals(later(1), chosen.last())
    }

    @Test fun choosingATimeLight() {
        compose.setContent { HauspostTheme(false) { WhenDialog(R.string.send_later, {}, now = monday) {} } }
        compose.waitForIdle()
        compose.onNode(isDialog()).captureRoboImage("build/screens/when-light.png")
        compose.onNodeWithText("Pick a day and time").performClick()
        compose.waitForIdle()
        compose.onNode(isDialog()).captureRoboImage("build/screens/when-day-light.png")
        compose.onNodeWithText("Continue").performClick()
        compose.waitForIdle()
        compose.onNode(isDialog()).captureRoboImage("build/screens/when-time-light.png")
    }

    @Test
    @Config(qualifiers = "w844dp-h390dp-land-xhdpi")
    fun choosingATimeOnItsSide() {
        compose.setContent { HauspostTheme(true) { WhenDialog(R.string.send_later, {}, now = monday) {} } }
        compose.onNodeWithText("Pick a day and time").performClick()
        compose.onNodeWithText("Continue").performClick()
        compose.waitForIdle()
        compose.onNode(isDialog()).captureRoboImage("build/screens/when-time-side.png")
        compose.onNodeWithText("OK").assertExists()
        compose.onNodeWithContentDescription("Type the time").assertDoesNotExist()
    }

    @Test fun timesFitTheHour() {
        fun names(at: java.time.ZonedDateTime) = timesToChoose(at).map { it.first }
        assertEquals(listOf(R.string.tomorrow_morning, R.string.monday_morning), names(monday.withHour(19)))
        assertEquals(listOf(R.string.later_today, R.string.tomorrow_morning), names(monday.minusDays(1))) // tomorrow is Monday
        val context = androidx.test.core.app.ApplicationProvider.getApplicationContext<android.app.Application>()
        fun due(at: java.time.ZonedDateTime) = dueTime(context, at.toInstant().toEpochMilli(), monday.toLocalDate()).replace('\u202f', ' ')
        assertEquals(listOf("9:41 AM", "tomorrow, 9:41 AM", "Sun, 9:41 AM", "Mon, Jan 14, 9:41 AM"), listOf(0L, 1, 6, 7).map { due(monday.plusDays(it)) })
    }

    @Test fun aScheduledMessageIsNotStoppedByLooking() {
        val did = mutableListOf<String>()
        val waiting = reply.copy(waiting = true, sendAt = later(1))
        compose.setContent { HauspostTheme(true) { DraftsScreen(inbox.copy(drafts = listOf(waiting, reply.copy(id = 9))), {}, { did += "open $it" }, { draft, at -> did += "${draft.id} ${at == null}" }) } }
        compose.onRoot().captureRoboImage("build/screens/drafts-scheduled.png")
        fun tap() = compose.onNodeWithText("Will be sent", substring = true).performClick()
        tap()
        compose.onNode(isDialog()).captureRoboImage("build/screens/scheduled-dark.png")
        compose.onNodeWithText("Cancel").performClick()
        tap()
        compose.onNodeWithText("Send now").performClick()
        tap()
        compose.onNodeWithText("Change time").performClick()
        compose.onNodeWithText("Tomorrow morning").performClick()
        tap()
        compose.onNodeWithText("Stop sending and edit").performClick()
        assertEquals(listOf("${reply.id} true", "${reply.id} false", "open ${reply.id}"), did)
    }

    @Test fun drawerUnfolded() = show("drawer-unfolded") { Drawer(3, 2, inbox.accounts, folders, {}, {}, {}, {}, {}, setOf("1", "1/b")) }

    @Test fun drawerUnfolds() {
        var open by mutableStateOf(emptySet<String>())
        val shown = mutableListOf<Folder>()
        compose.setContent { HauspostTheme { Drawer(3, 2, listOf(home), folders, {}, {}, { shown += it }, {}, {}, open, { open = if (it in open) open - it else open + it }) } }
        compose.onNodeWithText("Travel").assertDoesNotExist()
        compose.onNodeWithText("Folders").performClick()
        compose.onNodeWithText("Norway").assertDoesNotExist()
        compose.onNodeWithContentDescription("Show folders in Travel").performClick()
        compose.onNodeWithText("Cabin").assertDoesNotExist()
        compose.onNodeWithContentDescription("Show folders in Norway").performClick()
        compose.onNodeWithText("Cabin").assertExists()
        compose.onNodeWithContentDescription("Hide folders in Travel").performClick()
        compose.onNodeWithText("Cabin").assertDoesNotExist()
        compose.onNodeWithText("Travel").performClick()
        assertEquals(listOf<Folder>(Folder.Own(1, "b")), shown)

        val context = androidx.test.core.app.ApplicationProvider.getApplicationContext<android.content.Context>()
        assertEquals(emptySet<String>(), OpenFolders.read(context))
        OpenFolders.save(context, open)
        assertEquals(setOf("1", "1/c"), OpenFolders.read(context))
    }

    @Test fun add1() = show("add-1") {
        AddAccountScreen(AddAccount(address = "sam@garden.example", server = "", error = MailException.ServerNotFound()), true, {}, {}, {}, {})
    }

    @Test fun add2() = show("add-2") {
        AddAccountScreen(
            AddAccount(2, "sam@garden.example", foundServer = "https://mail.garden.example/jmap/session", username = "sam@garden.example", password = "secret"),
            true, {}, {}, {}, {},
        )
    }

    private val gmail = AddAccount(2, "sam.hollis@gmail.com", foundServer = "imaps://imap.gmail.com/?smtp=smtps%3A%2F%2Fsmtp.gmail.com", username = "sam.hollis@gmail.com")

    @Test fun addGmail() = show("add-gmail") { AddAccountScreen(gmail, true, {}, {}, {}, {}) }

    private val yahoo = AddAccount(2, "sam.hollis@yahoo.com", foundServer = "imaps://imap.mail.yahoo.com/?smtp=smtps%3A%2F%2Fsmtp.mail.yahoo.com", username = "sam.hollis@yahoo.com")

    @Test fun addGoogleInTheBrowser() = show("add-google") { AddAccountScreen(gmail.copy(google = true), true, {}, {}, {}, {}) }

    @Test fun addGoogleNotAllowed() = show("add-google-not-allowed", dark = false) { AddAccountScreen(gmail.copy(google = true, error = MailException.NotAllowed()), true, {}, {}, {}, {}) }

    @Test fun addYahoo() = show("add-yahoo") { AddAccountScreen(yahoo, true, {}, {}, {}, {}) }

    @Test fun addYahooRefused() = show("add-yahoo-refused", dark = false) {
        AddAccountScreen(yahoo.copy(password = "secret", error = MailException.AuthFailed()), true, {}, {}, {}, {})
    }

    @Test fun addGmailRefused() = show("add-gmail-refused", dark = false) {
        AddAccountScreen(gmail.copy(password = "secret", error = MailException.AuthFailed()), true, {}, {}, {}, {})
    }

    @Test
    @Config(qualifiers = "w390dp-h844dp-xhdpi", fontScale = 1.6f)
    fun addGmailWithLargeText() = show("add-gmail-large-text") { AddAccountScreen(gmail, true, {}, {}, {}, {}) }

    @Test fun addImap() = show("add-imap") {
        val server = "imaps://imap.bigmail.example:993/?smtp=smtp%2Bstarttls%3A%2F%2Fsmtp.bigmail.example%3A587%2F"
        AddAccountScreen(AddAccount(2, "sam@bigmail.example", foundServer = server, username = "sam@bigmail.example"), true, {}, {}, {}, {})
    }

    @Test fun add3() = show("add-3") {
        val found = listOf(FoundAccount("a", "sam@garden.example", true), FoundAccount("b", "plot@garden.example", false))
        AddAccountScreen(AddAccount(3, name = "Garden", color = 3, found = found), true, {}, {}, {}, {})
    }

    @Test fun add() = show("add") { AddAccountScreen(AddAccount(), true, {}, {}, {}, {}) }

    @Test fun notifications() = show("notifications") {
        NotificationsScreen(Delivery.Regular, inbox.accounts, true, false, true, {}, {}, {}, {}, {}, {}, onlyPriority = false)
    }

    @Test fun notificationsRestricted() = show("notifications-restricted", dark = false) {
        NotificationsScreen(Delivery.Instant, inbox.accounts, true, false, true, {}, {}, {}, {}, {}, {})
    }

    private val prize = row(studio, "Prize Office", "You have been selected", "Claim your reward before midnight today.", at("08:10"), spam = true)

    @Test fun possibleSpam() = show("inbox-possible-spam") {
        Inbox(inbox.copy(new = new + prize, seen = seen + prize.copy(thread = "old")))
    }

    @Test fun possibleSpamOpen() = show("conversation-possible-spam", dark = false) {
        ConversationScreen(conversation.copy(messages = conversation.messages.map { it.copy(possibleSpam = true) }), home, {}, {}, {}, {}, {}, {}, {})
    }

    @Test fun spamOpen() = show("conversation-spam") { ConversationScreen(conversation.copy(from = Folder.Spam), home, {}, null, {}, {}, {}, {}, {}) }

    @Composable
    private fun Searching(search: Search, onSearch: (String, Boolean) -> Unit = { _, _ -> }, onAccount: (Long?) -> Unit = {}, onOpen: (InboxRow) -> Unit = {}) =
        SearchScreen(inbox, search, search.words, onSearch, onAccount, {}, onOpen, { _, _ -> })

    private val found = Search("cabin plan", rows = new.take(1).map { Found(it, false) } + seen.map { Found(it.copy(preview = "Here is what we talked about."), true) })

    @Test fun search() = show("search") { Searching(found) }

    @Test fun searchLight() = show("search-light", dark = false) { Searching(found.copy(attached = true, account = 2, busy = true, failed = setOf(2L))) }

    @Test fun searchStart() = show("search-start") { Searching(Search()) }

    @Test fun searchFindsNothing() = show("search-nothing") { Searching(Search("xyzzy")) }

    private val bySender = Search("cabin from:no", people = listOf("Nora Lindqvist <nora@lindqvist.example>", "Noah Berg <noah@berg.example>", "no-reply@parcels.example"), rows = found.rows.take(1))

    @Test fun searchCompletesTheSender() {
        var text by mutableStateOf("cabin")
        compose.setContent {
            HauspostTheme { SearchScreen(inbox, bySender.copy(words = text, people = if (text.endsWith("from:")) bySender.people else emptyList()), text, { now, _ -> text = now }, {}, {}, {}, { _, _ -> }) }
        }
        compose.onNodeWithText("From…").performClick()
        compose.runOnIdle { assertEquals("cabin from:", text) }
        compose.onNodeWithText("Noah Berg <noah@berg.example>").performClick()
        compose.runOnIdle { assertEquals("cabin from:noah@berg.example ", text) }
        compose.onNodeWithText("Noah Berg <noah@berg.example>").assertDoesNotExist()
    }

    @Test fun searchSender() {
        compose.setContent { HauspostTheme { Box(Modifier.fillMaxSize().background(LocalPalette.current.background)) { Searching(bySender) } } }
        compose.onNodeWithContentDescription("Search mail").performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.RequestFocus)
        compose.onRoot().captureRoboImage("build/screens/search-sender.png")
    }

    @Test fun searchChanges() {
        val did = mutableListOf<String>()
        compose.setContent { HauspostTheme { Searching(found, { text, attached -> did += "$text $attached" }, { did += "account $it" }, { did += it.sender }) } }
        compose.onNodeWithText("With attachment").performClick()
        compose.onNodeWithContentDescription("Clear").performClick()
        compose.onNodeWithText("Tomás Rey").performClick()
        assertEquals(listOf("cabin plan true", " false", "Tomás Rey"), did)
    }

    private val withFiles = conversation.copy(messages = conversation.messages.map {
        it.copy(hasAttachment = true, attachments = listOf(
            Attachment("Floor plan, second pass, with the notes from Thursday.pdf", "application/pdf", 2_400_000u), Attachment("porch.jpg", "image/jpeg", 840_000u), Attachment("file", "", 300u),
        ))
    }, files = mapOf(FileKey("2", 1) to FileState.Loading, FileKey("2", 2) to FileState.Failed))

    @Test fun conversationWithAttachment() = show("conversation-attachment") { ConversationScreen(withFiles, home, {}, {}, {}, {}, {}, {}, {}) }

    @Test fun conversationWithAttachmentLight() = show("conversation-attachment-light", dark = false) { ConversationScreen(withFiles, home, {}, {}, {}, {}, {}, {}, {}) }

    @Test fun filesOpen() {
        val did = mutableListOf<String>()
        compose.setContent { HauspostTheme { ConversationScreen(withFiles, home, {}, {}, {}, {}, {}, {}, {}, onFile = { message, index, file -> did += "$message $index ${file.name}" }) } }
        compose.onNodeWithText("porch.jpg").performClick()
        compose.onNodeWithContentDescription("Save porch.jpg").assertExists()
        assertEquals(listOf("2 1 porch.jpg"), did)
    }

    @Test fun folder() = show("folder") {
        FolderScreen(inbox.copy(folders = folders), OpenFolder(Folder.Own(1, "b"), (new + seen).filter { it.account == 1L }.mapIndexed { i, it -> Found(it, i > 0) }, loading = false), {}, {}, {})
    }

    @Test fun sentMail() = show("sent", dark = false) {
        val rows = listOf(row(home, "Nora Lindqvist, Per Dahl", "Re: Cabin keys", "Thank you, we will take good care of it.", at("10:02"))) + seen.filter { it.account != 3L }
        FolderScreen(inbox, OpenFolder(Folder.Sent, rows.map { Found(it, true) }, loading = false, failed = true), {}, {}, {})
    }

    @Test fun foldersOfOneAccount() {
        val open = OpenFolder(Folder.Archive, (new + seen).map { Found(it, true) }, loading = false)
        var state by mutableStateOf(inbox)
        compose.setContent { HauspostTheme(true) { Box(Modifier.background(LocalPalette.current.background)) { FolderScreen(state, open, {}, {}, {}, onTab = { state = state.copy(listTabs = setOfNotNull(it)) }) } } }
        compose.onRoot().captureRoboImage("build/screens/archive-all.png")
        val hidden = (new + seen).first { it.account != 3L }.subject
        compose.onNodeWithText(hidden).assertExists()
        compose.onAllNodesWithText(inbox.accounts.first { it.id == 3L }.name)[0].performClick()
        compose.onNodeWithText(hidden).assertDoesNotExist()
        compose.onRoot().captureRoboImage("build/screens/archive-one.png")
    }

    /** The end of the list asks for more, once for each page. */
    @Test fun folderAsksForMore() {
        var asked = 0
        var open by mutableStateOf(OpenFolder(Folder.Sent, seen.map { Found(it, true) }, loading = false, more = true))
        compose.setContent { HauspostTheme { FolderScreen(inbox, open, {}, {}, { asked++; open = open.copy(loading = true) }) } }
        compose.waitForIdle()
        assertEquals(1, asked)
        open = open.copy(loading = false)
        compose.waitForIdle()
        assertEquals(2, asked)
        open = open.copy(loading = false, more = false)
        compose.waitForIdle()
        assertEquals(2, asked)
    }

    @Test fun moveSomewhere() = show("move") { MoveDialog(conversation.copy(from = Folder.Sent).targets(folders), {}, { _, _ -> }) }

    @Test fun whereMailCanGo() {
        fun names(open: OpenConversation) = open.targets(folders).map { (folder, own) -> own?.name ?: folder.javaClass.simpleName }
        assertEquals(listOf("Allotment", "Travel", "Norway", "Cabin"), names(conversation))
        assertEquals(listOf("Inbox", "Archive", "Allotment", "Travel", "Cabin"), names(conversation.copy(from = Folder.Own(1, "c"))))
        assertEquals(listOf("Inbox"), names(conversation.copy(account = 3, from = Folder.Archive)))
        assertEquals(emptyList<String>(), names(conversation.copy(account = 3))) // Archive has its own button
    }

    @Test fun deletedOpen() = show("conversation-trash") { ConversationScreen(conversation.copy(from = Folder.Trash, inInbox = false), home, {}, null, {}, {}, {}, {}, {}, folders = folders) }

    @Test fun conversationWithFolders() = show("conversation-folders") { ConversationScreen(conversation, home, {}, {}, {}, {}, {}, {}, {}, folders = folders) }

    @Test fun spam() = show("spam") { FolderScreen(inbox, OpenFolder(Folder.Spam, (listOf(prize) + seen).map { Found(it, true) }, loading = false), {}, {}, {}) }

    private val reply = Draft(
        1, 1, "a", "Nora Lindqvist <nora@lindqvist.example>", "", "", "Re: Cabin keys for the weekend",
        "We should be there around seven on Friday. Thank you for the firewood, and for asking Per about the heating.",
        "On December 25, 2026 at 09:42, Nora Lindqvist wrote:",
        "The spare set is in the blue tin on the porch shelf. The front lock sticks when it is cold, so lift the handle as you turn.\n\nNora",
        false, emptyList(), false, false, at("09:50"), false, null,
    )

    @Composable
    private fun Compose(composing: Composing) = ComposeScreen(composing, inbox.accounts, inbox.senders, {}, {}, {}, {}, {})

    @Test fun composeReplyDark() = show("compose-reply-dark") { Compose(Composing(reply, untouched = false, saved = true)) }

    @Test fun composeReplyLight() = show("compose-reply-light", dark = false) { Compose(Composing(reply, untouched = false, saved = true)) }

    @Test fun composeSuggestsPeople() = show("compose-new") {
        val empty = reply.copy(to = "no", subject = "", body = "", quoteIntro = "", quote = "", cc = "per@dahl.example")
        Compose(Composing(empty.copy(to = ""), untouched = true, people = listOf("Nora Lindqvist <nora@lindqvist.example>", "Noah Berg <noah@berg.example>"), error = MailException.BadAddress("no")))
    }

    private val attached = listOf(
        DraftFile(1, "Cabin inventory and everything we still have to buy.pdf", "application/pdf", 482_000u), DraftFile(2, "porch.jpg", "image/jpeg", 2_300_000u),
    )

    @Test fun composeDraftOfAnotherApp() = show("compose-formatted") { Compose(Composing(reply.copy(onServer = true, formatted = true, quoteIntro = "", quote = ""), untouched = false)) }

    private val styled = reply.copy(
        body = "Around seven on Friday. We bring:\n• firewood\n• the spare keys\n\nThe way is described here.", quoteFormatted = true,
        styles = listOf(
            Span(0u, 22u, Style.Bold), Span(36u, 44u, Style.Italic), Span(36u, 44u, Style.Strike), Span(36u, 44u, Style.Underline),
            Span(84u, 88u, Style.Link("https://cabin.example/way")),
        ),
    )

    @Composable
    private fun Writing(draft: Draft, write: ((Draft) -> Draft) -> Unit = {}) =
        ComposeScreen(Composing(draft, untouched = false, saved = true), inbox.accounts, inbox.senders, write, {}, {}, {}, {})

    @Test fun composeWithFormatting() = show("compose-styles") { Writing(styled) }

    @Test fun composeWithFormattingLight() = show("compose-styles-light", dark = false) { Writing(styled) }

    @Test fun formattingWithTheButtons() {
        var draft by mutableStateOf(reply.copy(body = "Hi "))
        compose.setContent { HauspostTheme { Writing(draft) { draft = it(draft) } } }
        fun tap(label: String) = compose.onNodeWithContentDescription(label).performClick()
        fun type(what: String) = compose.onNodeWithContentDescription("Message").performTextInput(what)
        compose.onNodeWithContentDescription("Message").performTextInputSelection(TextRange(3))
        tap("Bold")
        compose.onNodeWithContentDescription("Bold").assertIsOn()
        type("Nora")
        compose.onNodeWithContentDescription("Bold").assertIsOn().performClick()
        type(",\n")
        tap("List")
        type("one")
        type("\n")
        compose.onRoot().captureRoboImage("build/screens/compose-bar.png")
        assertEquals("Hi Nora,\n• one\n• ", draft.body)
        assertEquals(listOf(Span(3u, 7u, Style.Bold)), draft.styles)
        type("\n")
        tap("Link")
        compose.onNodeWithText("Set link").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Text").performTextInput("The way")
        compose.onNodeWithContentDescription("Address").performTextInput("cabin.example")
        compose.onRoot().captureRoboImage("build/screens/compose-link.png")
        compose.onNodeWithText("Set link").performClick()
        assertEquals("Hi Nora,\n• one\nThe way", draft.body)
        assertEquals(Span(15u, 22u, Style.Link("https://cabin.example")), draft.styles.last())
        compose.onNodeWithContentDescription("Link").assertIsOn().performClick()
        compose.onNodeWithText("Remove link").performClick()
        assertEquals(1, draft.styles.size)
    }

    @Test fun discardingSaysWhatHappensElsewhere() {
        var onServer by mutableStateOf(false)
        compose.setContent { HauspostTheme { Compose(Composing(reply.copy(onServer = onServer), untouched = false)) } }
        compose.onNodeWithContentDescription("Discard draft").performClick()
        compose.onNodeWithText("It is deleted in your other mail apps too.").assertDoesNotExist()
        compose.runOnIdle { onServer = true }
        compose.onNodeWithText("It is deleted in your other mail apps too.").assertExists()
    }

    @Test fun composeWithFiles() = show("compose-files") {
        ComposeScreen(Composing(reply.copy(files = attached), untouched = false, tooLarge = listOf("holiday film.mp4")), inbox.accounts, inbox.senders, {}, {}, {}, {}, {}, attaching = true)
    }

    @Test fun composeWithFilesLight() = show("compose-files-light", dark = false) { Compose(Composing(reply.copy(files = attached), untouched = false, saved = true)) }

    @Test fun filesCanBeRemoved() {
        val did = mutableListOf<String>()
        var attaching by mutableStateOf(true)
        compose.setContent {
            HauspostTheme { ComposeScreen(Composing(reply.copy(files = attached), untouched = false), inbox.accounts, inbox.senders, {}, {}, {}, {}, { did += "send" }, attaching = attaching, onDetach = { did += "remove $it" }) }
        }
        compose.onNodeWithText("Send").performClick() // not yet
        compose.onNodeWithContentDescription("Remove porch.jpg").performClick()
        compose.runOnIdle { attaching = false }
        compose.onNodeWithText("Send").performClick()
        assertEquals(listOf("remove 2", "send"), did)
    }

    @Test fun drafts() = show("drafts") {
        DraftsScreen(inbox.copy(drafts = listOf(
            reply.copy(files = attached), reply.copy(id = 2, account = 3, to = "petra@vance.example", subject = "Invoice 2041", waiting = true),
            reply.copy(id = 3, account = 2, to = "", subject = "", error = "message too large"),
        )), {}, {})
    }

    @Test fun namesOfRecipients() =
        assertEquals("Nora, bob@example.org, Doe, Jane, x@y.org", namesOnly("Nora <nora@example.org>, bob@example.org, \"Doe, Jane\" <jane@example.org>, <x@y.org>"))

    @Test fun draftsOfOneAccount() {
        val state = mutableStateOf(inbox.copy(drafts = listOf(reply, reply.copy(id = 2, account = 3, subject = "Invoice 2041"))))
        compose.setContent { HauspostTheme(true) { Box(Modifier.background(LocalPalette.current.background)) { DraftsScreen(state.value, {}, {}, onTab = { state.value = state.value.copy(listTabs = setOfNotNull(it)) }) } } }
        val (mine, other) = listOf(reply.account, 3L).map { id -> inbox.accounts.first { it.id == id }.name }
        compose.onAllNodesWithText(other).assertCountEquals(2) // its tab, and the draft
        compose.onAllNodesWithText(other)[0].performClick()
        compose.onNodeWithText("Invoice 2041").assertExists()
        compose.onNodeWithText(reply.subject).assertDoesNotExist()
        compose.onAllNodesWithText(other).assertCountEquals(1) // no need to say it on each
        compose.onRoot().captureRoboImage("build/screens/drafts-one.png")
        compose.onNodeWithText(mine).performClick()
        compose.onNodeWithText(reply.subject).assertExists()
        state.value = state.value.copy(accounts = inbox.accounts.filter { it.id == 3L }, drafts = state.value.drafts.drop(1), listTabs = emptySet())
        compose.onNodeWithText(other).assertDoesNotExist() // no tabs for one account
    }

    @Test fun messageNotSent() = show("inbox-not-sent") { Inbox(inbox.copy(drafts = listOf(reply.copy(error = "message too large")))) }

    private val broken = inbox.copy(
        drafts = listOf(reply.copy(error = "message too large"), reply.copy(id = 2, error = "message too large")),
        problems = mapOf(1L to MailException.Offline("x"), 2L to MailException.AuthFailed(), 3L to MailException.Other("the server closed the connection")),
    )

    @Test fun problemsDark() = show("inbox-problems-dark") { Inbox(broken) }

    @Test fun problemsLight() = show("inbox-problems-light", dark = false) { Inbox(broken) }

    @Test fun problemsLeadToWhatHelps() {
        val did = mutableListOf<String>()
        compose.setContent { HauspostTheme { InboxScreen(broken, {}, {}, {}, {}, {}, { _, _, _ -> }, {}, {}, {}, { did += "drafts" }, { did += "account $it" }) } }
        compose.onNodeWithText("2 messages were not sent").performClick()
        compose.onNodeWithText("Studio: sign-in was refused").performClick()
        assertEquals(listOf("drafts", "account 2"), did)
    }

    @Test fun refusedAccountPage() = show("account-refused") { AccountScreen(studio, {}, {}, {}, refused = true) }

    @Test fun aReplyWaitsForTheText() {
        val did = mutableListOf<Boolean>()
        val waiting = conversation.copy(messages = conversation.messages.map { it.copy(loaded = false) }, inInbox = false)
        compose.setContent { HauspostTheme { ConversationScreen(waiting, home, {}, { did += it }, {}, {}, {}, {}, {}) } }
        compose.onNodeWithText("Reply").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Archive").assertDoesNotExist()
        compose.onNodeWithContentDescription("Delete").assertExists()
        assertEquals(emptyList<Boolean>(), did)
    }

    @Test fun aMailStaysOpenWhenAnAnswerArrives() {
        val first = conversation.messages.last().copy(id = "a", html = null, text = "The first text")
        var open by mutableStateOf(conversation.copy(messages = listOf(first), loading = false))
        compose.setContent { HauspostTheme { ConversationScreen(open, home, {}, {}, {}, {}, {}, {}, {}) } }
        compose.onNodeWithText("The first text").assertExists()
        open = open.copy(messages = listOf(first.copy(id = "0", text = "An older text"), first, first.copy(id = "b", text = "The answer")))
        compose.onNodeWithText("The first text").assertExists()
        compose.onNodeWithText("The answer").assertExists()
        compose.onNodeWithText("An older text").assertDoesNotExist()
        open = open.copy(messages = emptyList())
        compose.onNodeWithText("This mail is no longer on the server").assertExists()
    }

    @Test fun listsKeepTheirPlace() {
        val rows = (1..100).map { inbox.new.first().copy(thread = "$it", subject = "Subject $it") }
        val places = Places()
        var shown by mutableStateOf("a")
        compose.setContent {
            HauspostTheme { if (shown != "mail") SearchScreen(inbox, Search("x", rows = rows.map { Found(it, true) }), "x", { _, _ -> }, {}, {}, {}, { _, _ -> }, list = places.at("search", shown)) }
        }
        compose.onAllNodes(hasScrollToIndexAction()).onLast().performScrollToIndex(50)
        compose.onNodeWithText("Subject 51").assertExists()
        shown = "mail"
        compose.onNodeWithText("Subject 51").assertDoesNotExist()
        shown = "a"
        compose.onNodeWithText("Subject 51").assertExists()
        shown = "b" // other words
        compose.onNodeWithText("Subject 1").assertExists()
        with(Places.Saver) { SaverScope { true }.save(places) }.let { saved -> assertEquals(0, Places.Saver.restore(saved!!)!!.at("search", "b").firstVisibleItemIndex) }
        shown = "a" // and back, as between Priority and Other
        compose.onNodeWithText("Subject 1").assertExists()
    }

    @Test fun marksForDates() {
        val zone = java.time.ZoneId.of("Europe/Berlin")
        val today = java.time.LocalDate.of(2026, 3, 11) // a Wednesday
        fun at(date: String) = java.time.LocalDateTime.parse(date).atZone(zone).toEpochSecond()
        val times = listOf("2026-03-12T01:00", "2026-03-11T00:00", "2026-03-10T23:59", "2026-03-09T10:00", "2026-03-05T00:00", "2026-03-04T23:59", "2026-02-28T10:00", "2025-04-01T00:00", "2025-03-31T23:59", "2023-07-01T10:00").map(::at)
        fun marks(times: List<Long>) = dev.hadenfeldt.hauspost.ui.dateMarks(times, 5, today, "Today", "Yesterday", zone).map { it.label to it.first }
        assertEquals(listOf("Today" to 5, "Yesterday" to 7, "Mon" to 8, "Thu" to 9, "Mar" to 10, "Feb" to 11, "Apr" to 12, "2025" to 13, "2023" to 14), marks(times))
        assertEquals(emptyList<Any>(), marks(emptyList()))
        assertEquals(listOf("2023" to 5), marks(times.takeLast(1)))
    }

    @Test fun fastScroll() {
        val start = System.currentTimeMillis() / 1000
        val times = (0 until 3000L).map { start - it * it * 25 } // years
        fun rows(count: Int) = times.take(count).mapIndexed { i, at -> inbox.seen.first().copy(thread = "$i", subject = "Subject $i", receivedAt = at) }
        var state by mutableStateOf(inbox.copy(seen = rows(200)))
        val did = mutableListOf<String>()
        compose.setContent {
            HauspostTheme(true) {
                InboxScreen(
                    state, {}, {}, {}, {}, { did += "open" }, { _, _, _ -> did += "swipe" }, {}, {}, {}, {},
                    onTimes = { times }, onNeed = { did += "need"; state = state.copy(seen = rows(it + 200)) },
                )
            }
        }
        val list = compose.onAllNodes(hasScrollToIndexAction()).onLast()
        // Unless it has been scrolled, the edge is like the rest of the list.
        list.performTouchInput { swipe(Offset(width - 10f, height * .8f), Offset(width - 10f, height * .6f), 2000) }
        fun first() = compose.onAllNodesWithText("Subject", substring = true).fetchSemanticsNodes().first().config[androidx.compose.ui.semantics.SemanticsProperties.Text].first { "Subject" in it.text }.text.removePrefix("Subject ").toInt()
        assertTrue("${first()}", first() in 0..30)
        compose.onRoot().captureRoboImage("build/screens/fast-scroll-marks.png")
        list.performTouchInput { down(Offset(width - 10f, height * .1f)); moveBy(Offset(0f, 60f)); moveTo(Offset(width - 10f, height * .2f)) }
        compose.onRoot().captureRoboImage("build/screens/fast-scroll-near.png")
        assertEquals(emptyList<String>(), did)
        list.performTouchInput { moveTo(Offset(width - 10f, height * .8f)) }
        compose.waitUntil(3000) { first() > 1000 }
        compose.onRoot().captureRoboImage("build/screens/fast-scroll-far.png")
        assertEquals(listOf("need"), did)
        list.performTouchInput { moveTo(Offset(width - 10f, 0f)) }
        compose.onNodeWithText("Subject 0").assertExists()
        list.performTouchInput { up() }
        // A tap there still opens the mail.
        did.clear()
        compose.onNodeWithText("Subject 1").performTouchInput { click(Offset(width - 2f, height / 2f)) }
        list.performTouchInput { click(Offset(width - 10f, height * .7f)) }
        assertEquals(listOf("open", "open"), did)
    }

    @Test fun searchSaysWhatIsMissing() {
        var asked = 0
        val rows = (1..200).map { Found(inbox.new.first().copy(thread = "$it"), it > 1) }
        compose.setContent {
            HauspostTheme { SearchScreen(inbox, Search("x", rows = rows, failed = setOf(home.id)), "x", { _, _ -> }, {}, {}, {}, { _, _ -> }, onAgain = { asked++ }) }
        }
        compose.onNodeWithText("The newest 200 conversations").assertExists()
        compose.onAllNodes(hasStateDescription("Unread")).assertCountEquals(1)
        compose.onNodeWithText("Try again").performClick()
        assertEquals(1, asked)
    }

    @Test fun accountChangesStayOnBack() {
        var saved: Account? = null
        var left = false
        compose.setContent { HauspostTheme { AccountScreen(studio, { left = true }, { saved = it }, {}) } }
        compose.onNodeWithContentDescription("Back").performClick()
        assertTrue(left && saved == null)
        compose.onNodeWithText(studio.name).performTextClearance()
        compose.onAllNodes(isToggleable()).onFirst().performClick()
        compose.onNodeWithContentDescription("Back").performClick()
        assertEquals(studio.copy(inUnified = !studio.inUnified), saved)
    }

    @Test fun composeForward() = show("compose-forward") {
        val intro = "---------- Forwarded message ----------\nFrom: Nora Lindqvist <nora@lindqvist.example>\nDate: December 25, 2026, 09:42\nSubject: Cabin keys for the weekend\nTo: alex@hollis.example"
        Compose(Composing(reply.copy(to = "", subject = "Fwd: Cabin keys for the weekend", body = "", quoteIntro = intro, forwarded = true, files = attached), untouched = true))
    }

    @Test fun readsWhatIsShared() {
        val file = android.net.Uri.parse("content://x/1")
        val send = android.content.Intent(android.content.Intent.ACTION_SEND)
        assertEquals(null, Shared.from(send))
        assertEquals(null, Shared.from(android.content.Intent(android.content.Intent.ACTION_MAIN).putExtra(android.content.Intent.EXTRA_TEXT, "x")))
        send.putExtra(android.content.Intent.EXTRA_STREAM, file).putExtra(android.content.Intent.EXTRA_SUBJECT, "a\n b").putExtra(android.content.Intent.EXTRA_EMAIL, arrayOf("a@x", "b@x"))
        assertEquals(Shared("a@x, b@x", "a b", "", listOf(file)), Shared.from(send))
        val several = android.content.Intent(android.content.Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(android.content.Intent.EXTRA_STREAM, arrayListOf(file, file))
        assertEquals(2, Shared.from(several)!!.files.size)
        assertEquals("text", Shared.from(android.content.Intent(android.content.Intent.ACTION_SEND).putExtra(android.content.Intent.EXTRA_TEXT, "text").putExtra(android.content.Intent.EXTRA_STREAM, "nonsense"))!!.text)
    }

    @Test fun replying() {
        val did = mutableListOf<Boolean?>()
        compose.setContent { HauspostTheme { ConversationScreen(conversation, home, {}, { did += it }, {}, {}, {}, {}, {}, onForward = { did += null }) } }
        compose.onNodeWithText("Reply").performClick()
        compose.onNodeWithText("Reply to all").performClick()
        compose.onNodeWithContentDescription("Forward").performClick()
        assertEquals(listOf(false, true, null), did)
    }

    @Test
    @Config(qualifiers = "w390dp-h844dp-xhdpi", fontScale = 1.6f)
    fun conversationWithLargeText() = show("conversation-large-text") {
        val long = conversation.messages.last().copy(address = "nora.lindqvist@your-bank.example.login.somewhere-else.example")
        ConversationScreen(conversation.copy(messages = listOf(long)), home, {}, {}, {}, {}, {}, {}, {})
        Box(Modifier.fillMaxSize()) { ToastBar(Toast.Read(Undo(NoHandle)), {}, {}, Modifier.align(Alignment.BottomCenter).padding(bottom = ReplyBarHeight)) }
    }

    @Test fun typingFillsTheDraft() {
        var draft by mutableStateOf(reply.copy(to = "", body = "", quoteIntro = "", quote = ""))
        var asked = ""
        compose.setContent {
            HauspostTheme {
                ComposeScreen(
                    Composing(draft, untouched = false, people = if (asked == "no") listOf("Nora <nora@x.example>") else emptyList()),
                    inbox.accounts, inbox.senders, { draft = it(draft) }, { asked = it }, {}, {}, {},
                )
            }
        }
        compose.onNodeWithContentDescription("To").performTextInput("per@x.example, no")
        compose.onNodeWithText("Nora <nora@x.example>").performClick()
        assertEquals("per@x.example, Nora <nora@x.example>, ", draft.to)
        compose.onNodeWithContentDescription("Message").performTextInput("Hi")
        compose.onNodeWithText("Home").performClick() // choose another sender
        compose.onNodeWithText("Studio").performClick()
        assertEquals(listOf("Hi", 2L), listOf(draft.body, draft.account))
    }

    @Test fun swipesCanBeChanged() {
        val did = mutableListOf<String>()
        var swipes by mutableStateOf(Swipes(Swipe.Delete, Swipe.None))
        compose.setContent { HauspostTheme { Inbox(inbox.copy(swipes = swipes), {}, { row, swipe, _ -> did += "$swipe ${row.sender}" }) } }
        fun nora() = compose.onNodeWithText("Nora", substring = true)
        nora().performTouchInput { swipeRight() }
        nora().performTouchInput { swipeLeft() }
        compose.runOnIdle { swipes = Swipes(Swipe.None, Swipe.Spam) }
        nora().performTouchInput { swipeRight() }
        nora().performTouchInput { swipeLeft() }
        compose.waitForIdle()
        assertEquals(listOf("Delete Nora Lindqvist", "Spam Nora Lindqvist"), did)
    }

    @Test fun swiping() {
        compose.setContent { HauspostTheme(true) { Inbox(inbox.copy(swipes = Swipes(Swipe.Delete, Swipe.Read))) } }
        compose.onNodeWithText("Nora", substring = true).performTouchInput { down(centerLeft); moveBy(androidx.compose.ui.geometry.Offset(400f, 0f)) }
        compose.onNodeWithText("Dad", substring = true).performTouchInput { down(1, centerRight); moveBy(1, androidx.compose.ui.geometry.Offset(-400f, 0f)) }
        compose.onRoot().captureRoboImage("build/screens/swiping.png")
    }

    @Composable
    private fun Settings(refused: Boolean = false, did: (String) -> Unit = {}) = SettingsScreen(
        Delivery.Regular, inbox.accounts, !refused, refused, { did("back") }, { did("inbox") }, { did("notifications") }, { did("contacts $it") }, { did(it.name) }, { did("log") },
    )

    @Test fun settings() = show("settings") { Settings() }

    @Test fun settingsLight() = show("settings-light", dark = false) { Settings(refused = true) }

    @Test
    @Config(qualifiers = "w390dp-h844dp-xhdpi", fontScale = 1.6f)
    fun settingsWithLargeText() = show("settings-large-text") { Settings() }

    @Test fun inboxSettings() = show("settings-inbox") { InboxSettings(PriorityState(size = 123_000_000)) }

    @Composable
    private fun InboxSettings(priority: PriorityState, onDownload: () -> Unit = {}, onRemove: () -> Unit = {}) =
        InboxSettingsScreen(Swipes(), listOf(Category.UPDATES), priority, {}, {}, { _, _ -> }, onDownload, onRemove)

    private val ready = PriorityState(size = 123_000_000, downloaded = 123_000_000)

    @Test fun inboxSettingsWithPriority() = show("settings-inbox-priority", dark = false) { InboxSettings(ready) }

    @Test fun inboxSettingsDownloading() = show("settings-inbox-downloading") { InboxSettings(PriorityState(size = 123_000_000, downloaded = 50_000_000, downloading = true)) }

    @Test fun turningPriorityOnAndOff() {
        val did = mutableListOf<String>()
        var priority by mutableStateOf(PriorityState(size = 123_000_000))
        compose.setContent { HauspostTheme { InboxSettings(priority, { did += "on" }, { did += "off" }) } }
        compose.onNodeWithText("Turn on", substring = true).performScrollTo().performClick()
        priority = ready
        compose.onNodeWithText("Turn off", substring = true).performScrollTo().performClick()
        assertEquals(listOf("on"), did) // asks first
        compose.onNodeWithText("Remove").performClick()
        assertEquals(listOf("on", "off"), did)
    }

    @Test fun settingsLeadToTheirPages() {
        val did = mutableListOf<String>()
        compose.setContent { HauspostTheme { Settings { did += it } } }
        for (line in listOf("Inbox", "Notifications", "Contacts", "Log", "Studio")) compose.onNodeWithText(line).performClick()
        assertEquals(listOf("inbox", "notifications", "contacts false", "log", "Studio"), did)
    }

    @Test fun logPage() = show("log") {
        LogScreen("12-25 10:00:01.120 ---- Hauspost 0.4.0, Android 16\n12-25 10:00:02.004 imap 1: connect imaps imap.gmail.com None: ok (182 ms)\n12-25 10:00:02.310 imap 1: SELECT [Gmail]/All Mail: ok, 5 lines (98 ms)", {}, {}, {})
    }

    @Test fun logWithTimes() = show("log-times") {
        LogScreen(
            "12-25 10:00:01.120 slow: inbox: read all (412 ms)\n\naccount 1: 20000 messages, 2857 unread\ndatabase: 85 MB\ntimes usual  slow   max (ms)\n   12    84   220   412 inbox: read all\n    3    16    17    17 switch Priority and Other",
            {}, {}, {}, measuring = true,
        )
    }

    @Test fun aLongLogOpensAtItsEnd() {
        var text by mutableStateOf("")
        compose.setContent { HauspostTheme { LogScreen(text, {}, {}, {}) } }
        compose.onNodeWithText("Nothing in the log yet.").assertExists()
        text = (0..6000).joinToString("\n") { "12-25 10:00:01.120 line $it" }
        compose.onNodeWithText("line 6000", substring = true).assertIsDisplayed()
    }

    @Test fun colors() = show("colors") {
        val many = AccountColor.entries.map { Account(it.ordinal + 1L, it.name, "x", true, it.ordinal.toUByte(), true) }
        Inbox(UiState(ready = true, accounts = many, seen = many.map { row(it, it.name, "Hello", "", at("08:00")) }))
    }

    @Test fun colorsLight() = show("colors-light", dark = false) {
        val many = AccountColor.entries.map { Account(it.ordinal + 1L, it.name, "x", true, it.ordinal.toUByte(), true) }
        Inbox(UiState(ready = true, accounts = many, seen = many.map { row(it, it.name, "Hello", "", at("08:00")) }))
    }

    @Test fun accountPageDark() = show("account-dark") { AccountScreen(studio.copy(color = 7u), {}, {}, {}) }

    @Test fun accountPage() = show("account", dark = false) { AccountScreen(studio, {}, {}, {}, hasPriority = true) }

    @Test fun turningOffACategory() {
        var categories by mutableStateOf(listOf(Category.UPDATES, Category.PROMOTIONS))
        compose.setContent {
            HauspostTheme(true) {
                InboxSettingsScreen(Swipes(), categories, PriorityState(), {}, {}, { c, on -> categories = if (on) categories + c else categories - c }, {}, {})
            }
        }
        compose.onNodeWithText("Promotions").performClick()
        compose.waitForIdle()
        assertEquals(listOf(Category.UPDATES), categories)
    }

    @Test fun choosingASwipe() {
        var swipes by mutableStateOf(Swipes())
        compose.setContent { HauspostTheme(true) { InboxSettingsScreen(swipes, emptyList(), PriorityState(), {}, { swipes = it }, { _, _ -> }, {}, {}) } }
        compose.onNodeWithText("Swipe left").performClick()
        compose.onNodeWithText("Delete").performClick()
        compose.waitForIdle()
        assertEquals(Swipes(Swipe.Archive, Swipe.Delete), swipes)
    }

    @Test fun renamingAnAccount() {
        var saved: Account? = null
        compose.setContent { HauspostTheme { AccountScreen(studio, {}, { saved = it }, {}, hasPriority = true) } }
        compose.onNodeWithText("Name").performTextReplacement("  Büro ")
        compose.onNodeWithText("Show in All").performClick()
        compose.onNodeWithText("Sort new mail").performClick()
        compose.onNodeWithText("Priority and Other").performClick()
        compose.onNodeWithText("Save").performClick()
        assertEquals(studio.copy(name = "Büro", inUnified = !studio.inUnified, sorting = false, priority = false), saved)
    }

    @Test fun swipesAndTapsDoWhatTheySay() {
        val did = mutableListOf<String>()
        compose.setContent {
            HauspostTheme { Inbox(inbox, { did += "open ${it.sender}" }, { row, swipe, seen -> did += "$swipe ${row.sender} $seen" }) }
        }
        compose.onNodeWithText("Nora", substring = true).assertIsDisplayed().performTouchInput { swipeRight() }
        compose.onNodeWithText("Petra", substring = true).performTouchInput { swipeLeft() }
        compose.onNodeWithText("Dad", substring = true).performTouchInput { swipeLeft() }
        compose.onNodeWithText("Ines", substring = true).performClick()
        compose.waitForIdle()
        assertEquals(listOf("Archive Nora Lindqvist false", "Read Petra Vance false", "Read Dad true", "open Ines Okafor"), did)
    }

    /** Otherwise the sender could stop a wide mail from being fitted to the screen. */
    @Test fun onlyOurViewportCounts() {
        val page = dev.hadenfeldt.hauspost.ui.htmlPage("<META content='width=600, initial-scale=1' name='viewport'><table width=600>", images = false, dark = false)
        assertEquals(1, Regex("viewport").findAll(page).count())
        assertTrue(page.contains("content=\"width=device-width\"") && page.endsWith("<table width=600>"))
    }

    @Test fun designedMailIsLockedDown() {
        val page = dev.hadenfeldt.hauspost.ui.htmlPage("<img src='https://t.example/x.gif'>", images = false, dark = false)
        assertTrue(page.indexOf("img-src data:;") in 0..<page.indexOf("t.example"))
        assertTrue(dev.hadenfeldt.hauspost.ui.isDesigned("<TABLE width=1>"))
        assertFalse(dev.hadenfeldt.hauspost.ui.isDesigned("<div dir=ltr>Hi<br></div>"))
    }

    private val signed = studio.copy(senderName = "Alex Hollis", signature = "Alex Hollis\nNorthlight Studio")

    @Test fun accountPageWriting() {
        compose.setContent { HauspostTheme(true) { Box(Modifier.background(LocalPalette.current.background)) { AccountScreen(signed, {}, {}, {}, sentAs = "Alex") } } }
        compose.onNodeWithText("Signature").performScrollTo()
        compose.onRoot().captureRoboImage("build/screens/account-writing.png")
    }

    @Test fun signatureAndNameAreSaved() {
        var saved: Account? = null
        compose.setContent { HauspostTheme { AccountScreen(studio, {}, { saved = it }, {}, sentAs = "Alex") } }
        compose.onNodeWithText("Your name").performScrollTo().performTextReplacement("Alex Hollis")
        compose.onNodeWithText("Signature").performScrollTo().performTextReplacement("Alex Hollis\nNorthlight Studio")
        compose.onNodeWithText("Save").performScrollTo().performClick()
        assertEquals(signed, saved)
    }

    @Test fun signatureFollowsTheSender() {
        val accounts = listOf(home, signed, team.copy(signature = "The team"))
        val from = { account: Account -> Sender(account.id, "1", account.username) }
        val draft = reply.copy(account = 1, identity = "1", body = "Hello")
        val asStudio = draft.sentBy(from(signed), accounts)
        assertEquals("Hello\n\nAlex Hollis\nNorthlight Studio", asStudio.body)
        assertEquals(5, asStudio.beforeSignature(accounts))
        assertEquals("Hello\n\nThe team", asStudio.sentBy(from(team), accounts).body)
        assertEquals(draft, asStudio.sentBy(from(home), accounts))
        val bold = asStudio.copy(styles = listOf(Span(0u, 9u, Style.Bold), Span(8u, 12u, Style.Italic))).sentBy(from(team), accounts)
        assertEquals(listOf(Span(0u, 5u, Style.Bold)), bold.styles)
        // What was changed by hand is not touched.
        assertEquals("Hello\n\nA.", asStudio.copy(body = "Hello\n\nA.").sentBy(from(team), accounts).body)
        assertEquals(asStudio.body, asStudio.sentBy(from(signed).copy(identity = "2"), accounts).body)
    }

    @Test fun writingStartsAboveTheSignature() {
        val accounts = listOf(home.copy(signature = "Alex"), signed)
        var draft by mutableStateOf(reply.copy(account = 1, identity = "1", body = "\n\nAlex"))
        val senders = listOf(Sender(1, "1", home.username), Sender(2, "1", signed.username))
        compose.setContent {
            HauspostTheme(true) { Box(Modifier.fillMaxSize().background(LocalPalette.current.background)) { ComposeScreen(Composing(draft, untouched = false), accounts, senders, { draft = it(draft) }, {}, {}, {}, {}) } }
        }
        compose.onNodeWithContentDescription("Message").performTextInput("Hello")
        compose.waitForIdle()
        assertEquals("Hello\n\nAlex", draft.body)
        compose.onNodeWithText("From").performClick()
        compose.onNodeWithText("Studio").performClick()
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Message").performTextInput("!")
        compose.waitForIdle()
        assertEquals("Hello!\n\nAlex Hollis\nNorthlight Studio", draft.body)
        compose.onRoot().captureRoboImage("build/screens/compose-signature.png")
    }

    private fun withPictures(always: Boolean, spam: Boolean = false) = parcel.copy(
        messages = parcel.messages.map { it.copy(text = null, html = "<table><tr><td><img src='https://t.example/x.gif'>News</td></tr></table>", showImages = always, possibleSpam = spam) },
    )

    @Test fun imagesCanAlwaysBeShown() {
        val did = mutableListOf<String>()
        var open by mutableStateOf(withPictures(false))
        compose.setContent {
            HauspostTheme(true) { ConversationScreen(open, home, {}, {}, {}, {}, {}, {}, {}, onImages = { address, on -> did += "$address $on"; open = withPictures(on) }) }
        }
        fun choose(text: String) {
            compose.onNodeWithContentDescription("More").performClick()
            compose.onNodeWithText(text).performClick()
            compose.waitForIdle()
        }
        choose("Always show images from this sender")
        compose.onNodeWithText("Show images").assertDoesNotExist()
        choose("Stop showing images from this sender")
        compose.onNodeWithText("Show images").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Show images").assertDoesNotExist()
        compose.onNodeWithText("Always from this sender").performClick() // offered in its place
        compose.waitForIdle()
        compose.onNodeWithText("Always from this sender").assertDoesNotExist()
        choose("Dark background")
        choose("Original colors")
        val address = parcel.messages.last().address
        assertEquals(listOf("$address true", "$address false", "$address true"), did)
        open = withPictures(false, spam = true)
        compose.waitForIdle()
        compose.onNodeWithText("Show images").performClick()
        compose.onNodeWithText("Always from this sender").assertDoesNotExist()
        compose.onNodeWithContentDescription("More").performClick()
        compose.onNodeWithText("Always show images from this sender").assertDoesNotExist()
    }

    private val designed = newsletter(request).let { open -> open.copy(messages = open.messages.map { it.copy(html = withPictures(false).messages.last().html, text = null) }) }

    @Test fun designedNewsletter() {
        compose.setContent { HauspostTheme(true) { Box(Modifier.background(LocalPalette.current.background)) { ConversationScreen(designed, home, {}, {}, {}, {}, {}, {}, {}) } } }
        compose.onRoot().captureRoboImage("build/screens/conversation-designed.png")
        compose.onNodeWithContentDescription("More").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Dark background").assertExists()
        compose.onNode(androidx.compose.ui.test.isPopup()).captureRoboImage("build/screens/mail-menu.png")
    }

    @Test
    @Config(qualifiers = "w390dp-h844dp-xhdpi", fontScale = 1.6f)
    fun designedNewsletterWithLargeText() = show("conversation-designed-large", dark = false) { ConversationScreen(designed, home, {}, {}, {}, {}, {}, {}, {}) }

    private fun appearance(name: String, look: Look) {
        compose.setContent { HauspostTheme(look) { Box(Modifier.fillMaxSize().background(LocalPalette.current.background)) { AppearanceScreen(look, {}, {}) } } }
        compose.onRoot().captureRoboImage("build/screens/$name.png")
    }

    @Test fun appearanceDark() = appearance("appearance-dark", Look(brightness = Brightness.Dark))

    @Test fun appearanceMaterialYou() = appearance("appearance-material-you", Look(Theme.MaterialYou, Brightness.Light))

    @Test fun appearancePostgelb() = appearance("appearance-postgelb", Look(Theme.Postgelb, Brightness.Light))

    @Test fun appearanceBlack() = appearance("appearance-black", Look(Theme.Moss, Brightness.Dark, black = true))

    @Test
    @Config(qualifiers = "w390dp-h844dp-xhdpi", fontScale = 1.6f)
    fun appearanceWithLargeText() = appearance("appearance-large-text", Look(Theme.HighContrast, Brightness.Light))

    @Test fun swipingChoosesATheme() {
        var look by mutableStateOf(Look(brightness = Brightness.Dark))
        compose.setContent { HauspostTheme(look) { AppearanceScreen(look, {}, { look = it }) } }
        compose.onNodeWithContentDescription("Graphite").performTouchInput { swipeLeft() }
        compose.waitForIdle()
        assertEquals(Theme.Paper, look.theme)
        compose.onNodeWithContentDescription("Fjord").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Light").performScrollTo().performClick()
        compose.onNodeWithText("Pure black").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(Look(Theme.Fjord, Brightness.Light, black = true), look)
        val app = androidx.test.core.app.ApplicationProvider.getApplicationContext<android.content.Context>()
        look.save(app)
        assertEquals(look, Look.of(app))
    }

    /** Text needs 4.5 to 1 to be easy to read, the bars of the accounts 3 to 1. */
    @Test fun everyThemeIsReadable() {
        val context = androidx.test.core.app.ApplicationProvider.getApplicationContext<android.content.Context>()
        val poor = mutableListOf<String>()
        for (theme in Theme.entries) for (dark in listOf(false, true)) run {
            val p = paletteOf(theme, dark, context)
            fun check(what: String, a: androidx.compose.ui.graphics.Color, b: androidx.compose.ui.graphics.Color, least: Double) {
                val contrast = androidx.core.graphics.ColorUtils.calculateContrast(a.toArgb(), b.toArgb())
                if (contrast < least) poor += "$theme dark=$dark $what: %.1f".format(contrast)
            }
            for ((where, back) in listOf("page" to p.background, "drawer" to p.drawer, "button" to p.button, "selected" to p.selected)) {
                check("ink on $where", p.ink, back, 4.5)
                check("accent on $where", p.accent, back, if (where == "page") 4.5 else 3.0)
                if (where != "selected") check("faint on $where", p.faint, back, 4.5)
            }
            check("danger", p.danger, p.background, 4.5)
            check("on accent", p.onAccent, p.accent, 4.5)
            p.accounts.forEachIndexed { i, color -> check("account $i", color, p.background, 3.0) }
        }
        assertEquals("", poor.joinToString("\n"))
    }

    /** What Android reads to show the start. */
    private fun startOf(look: Look): Pair<Int, android.graphics.drawable.AnimatedVectorDrawable> {
        val context = androidx.test.core.app.ApplicationProvider.getApplicationContext<android.content.Context>()
        val themed = android.view.ContextThemeWrapper(context, Start.style(look))
        val read = themed.obtainStyledAttributes(intArrayOf(android.R.attr.windowSplashScreenBackground, android.R.attr.windowSplashScreenAnimatedIcon))
        return read.getColor(0, 0) to (read.getDrawable(1) as android.graphics.drawable.AnimatedVectorDrawable)
    }

    private fun startsInTheColorsOfTheApp() {
        val context = androidx.test.core.app.ApplicationProvider.getApplicationContext<android.content.Context>()
        val night = context.resources.configuration.isNightModeActive
        val wanted = mutableListOf<String>()
        val found = mutableListOf<String>()
        for (theme in Theme.entries) for (brightness in Brightness.entries) for (black in listOf(false, true)) {
            val dark = if (brightness == Brightness.System) night else brightness == Brightness.Dark
            val themed = android.view.ContextThemeWrapper(context, Start.style(Look(theme, brightness, black)))
            val read = themed.obtainStyledAttributes(intArrayOf(R.attr.startBackground, R.attr.startMark))
            val palette = paletteOf(theme, dark, context)
            val back = if (dark && black) android.graphics.Color.BLACK else palette.background.toArgb()
            wanted += "$theme $brightness $black " + listOf(back, palette.accent.toArgb()).map(Integer::toHexString)
            found += "$theme $brightness $black " + listOf(read.getColor(0, 0), read.getColor(1, 0)).map(Integer::toHexString)
        }
        assertEquals((wanted - found.toSet()).joinToString("\n"), (found - wanted.toSet()).joinToString("\n"))
    }

    @Test fun startLight() = startsInTheColorsOfTheApp()

    @Test @Config(qualifiers = "+night") fun startDark() = startsInTheColorsOfTheApp()

    @Test fun startMoves() {
        val (back, logo) = startOf(Look(Theme.Fjord, Brightness.Dark))
        assertEquals(paletteOf(Theme.Fjord, true, androidx.test.core.app.ApplicationProvider.getApplicationContext()).background.toArgb(), back)
        val type = logo.javaClass
        // Android would move it on another thread, which a test does not have.
        type.getDeclaredMethod("forceAnimationOnUI").apply { isAccessible = true }.invoke(logo)
        val size = 288
        logo.setBounds(0, 0, size, size)
        val all = android.graphics.Bitmap.createBitmap(size * 5, size, android.graphics.Bitmap.Config.ARGB_8888)
        val canvas = android.graphics.Canvas(all).apply { drawColor(back) }
        fun filled() = (0 until size).sumOf { y -> (0 until size).count { x -> all.getPixel(size * 4 + x, y) != back } }
        org.robolectric.shadows.ShadowChoreographer.setPaused(true)
        org.robolectric.shadows.ShadowChoreographer.setFrameDelay(java.time.Duration.ofMillis(10))
        logo.start()
        assertEquals(320L, type.getMethod("getTotalDuration").invoke(logo))
        for ((i, wait) in listOf(0L, 60L, 80L, 110L, 200L).withIndex()) {
            org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(wait))
            canvas.save()
            canvas.translate(size * i.toFloat(), 0f)
            logo.draw(canvas)
            canvas.restore()
        }
        java.io.File("build/screens").mkdirs()
        java.io.File("build/screens/start.png").outputStream().use { all.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
        assertTrue("${filled()}", filled() > size * size / 20)
        assertEquals(listOf(200L, 0L, 320L, 0L), java.time.Instant.EPOCH.let { t ->
            val takes = java.time.Duration.ofMillis(320)
            listOf(Start.left(t, takes, t.plusMillis(120)), Start.left(t, takes, t.plusMillis(900)), Start.left(t, takes, t.minusMillis(50)), Start.left(null, null, t))
        })
    }
}
