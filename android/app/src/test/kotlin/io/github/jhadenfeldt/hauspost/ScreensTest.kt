package io.github.jhadenfeldt.hauspost

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.test.swipeRight
import com.github.takahirom.roborazzi.captureRoboImage
import io.github.jhadenfeldt.hauspost.ui.AddAccountScreen
import io.github.jhadenfeldt.hauspost.ui.ConversationScreen
import io.github.jhadenfeldt.hauspost.ui.Drawer
import io.github.jhadenfeldt.hauspost.ui.HauspostTheme
import io.github.jhadenfeldt.hauspost.ui.InboxScreen
import io.github.jhadenfeldt.hauspost.ui.LocalPalette
import io.github.jhadenfeldt.hauspost.ui.ToastBar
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
import uniffi.hauspost.FoundAccount
import uniffi.hauspost.InboxRow
import uniffi.hauspost.MailException
import uniffi.hauspost.Message
import uniffi.hauspost.NoHandle
import uniffi.hauspost.Undo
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

    private fun row(a: Account, from: String, subject: String, preview: String, time: Long, clip: Boolean = false, n: Int = 1) =
        InboxRow(a.id, subject, from, subject, preview, time, false, clip, n.toUInt())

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
        counts = mapOf(null to 3, 1L to 1, 2L to 1, 3L to 1),
    )
    private val conversation = OpenConversation(
        1, "t", "Cabin keys for the weekend", loading = false,
        messages = listOf(
            Message("1", "Alex", home.username, "", "Could we borrow the cabin from Friday to Sunday?", at("10:00", 3), true, "Could we borrow the cabin?", null),
            Message(
                "2", "Nora Lindqvist", "nora@lindqvist.example", "", "", at("09:42"), true,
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
    private fun Inbox(state: UiState, onOpen: (InboxRow) -> Unit = {}, onArchive: (InboxRow) -> Unit = {}, onSeen: (InboxRow) -> Unit = {}) =
        InboxScreen(state, {}, {}, {}, {}, onOpen, onArchive, onSeen, {})

    @Test fun inboxDark() = show("inbox-dark") { Inbox(inbox) }

    @Test fun inboxLight() = show("inbox-light", dark = false) { Inbox(inbox) }

    @Test fun nothingNew() = show("nothing-new") {
        Inbox(inbox.copy(new = emptyList(), counts = emptyMap(), problems = mapOf(1L to MailException.Offline("x"))))
        Box(Modifier.fillMaxSize()) { ToastBar(Toast(true, Undo(NoHandle)), {}, {}, Modifier.align(Alignment.BottomCenter)) }
    }

    @Test
    @Config(qualifiers = "w390dp-h844dp-xhdpi", fontScale = 1.6f)
    fun inboxWithLargeText() = show("inbox-large-text") { Inbox(inbox) }

    @Test fun conversationDark() = show("conversation-dark") { ConversationScreen(conversation, home, {}, {}, {}) }

    @Test fun conversationLight() = show("conversation-light", dark = false) { ConversationScreen(conversation, home, {}, {}, {}) }

    @Test fun drawer() = show("drawer") { Drawer(inbox.accounts, 3, {}, {}, {}) }

    @Test fun add1() = show("add-1") {
        AddAccountScreen(AddAccount(address = "sam@garden.example", server = "", error = MailException.ServerNotFound()), true, {}, {}, {}, {})
    }

    @Test fun add2() = show("add-2") {
        AddAccountScreen(
            AddAccount(2, "sam@garden.example", foundServer = "https://mail.garden.example/jmap/session", username = "sam@garden.example", password = "secret"),
            true, {}, {}, {}, {},
        )
    }

    @Test fun add3() = show("add-3") {
        val found = listOf(FoundAccount("a", "sam@garden.example", true), FoundAccount("b", "plot@garden.example", false))
        AddAccountScreen(AddAccount(3, name = "Garden", color = 3, found = found), true, {}, {}, {}, {})
    }

    @Test fun swipesAndTapsDoWhatTheySay() {
        val did = mutableListOf<String>()
        compose.setContent {
            HauspostTheme { Inbox(inbox, { did += "open ${it.sender}" }, { did += "archive ${it.sender}" }, { did += "seen ${it.sender}" }) }
        }
        compose.onNodeWithText("Nora", substring = true).assertIsDisplayed().performTouchInput { swipeRight() }
        compose.onNodeWithText("Petra", substring = true).performTouchInput { swipeLeft() }
        compose.onNodeWithText("Dad", substring = true).performTouchInput { swipeLeft() } // already read
        compose.onNodeWithText("Ines", substring = true).performClick()
        compose.waitForIdle()
        assertEquals(listOf("archive Nora Lindqvist", "seen Petra Vance", "open Ines Okafor"), did)
    }

    @Test fun designedMailIsLockedDown() {
        val page = io.github.jhadenfeldt.hauspost.ui.htmlPage("<img src='https://t.example/x.gif'>", images = false, dark = false)
        assertTrue(page.indexOf("img-src data:;") in 0..<page.indexOf("t.example"))
        assertTrue(io.github.jhadenfeldt.hauspost.ui.isDesigned("<TABLE width=1>"))
        assertFalse(io.github.jhadenfeldt.hauspost.ui.isDesigned("<div dir=ltr>Hi<br></div>"))
    }
}
