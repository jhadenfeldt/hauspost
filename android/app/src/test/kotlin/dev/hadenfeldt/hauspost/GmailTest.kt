package dev.hadenfeldt.hauspost

import android.app.Application
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import uniffi.hauspost.Mail
import uniffi.hauspost.MailException
import uniffi.hauspost.Secrets
import java.net.InetAddress
import java.net.ServerSocket
import kotlin.concurrent.thread

/** Adding a Gmail account asks for nothing but the app password. Google's servers are played by this test. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], application = Application::class)
class GmailTest {
    @get:Rule val folder = TemporaryFolder()

    private object NoSecrets : Secrets {
        override fun load(key: String) = null
        override fun save(key: String, secret: String) = Unit
        override fun remove(key: String) = Unit
    }

    /** Answers each line. */
    private fun serve(greeting: String, answer: (String) -> String): Int {
        val server = ServerSocket(0, 9, InetAddress.getByName("127.0.0.1"))
        thread(isDaemon = true) {
            while (true) {
                val client = server.accept()
                thread(isDaemon = true) {
                    client.use {
                        val out = it.getOutputStream()
                        out.write("$greeting\r\n".toByteArray())
                        it.getInputStream().bufferedReader().forEachLine { line -> out.write("${answer(line)}\r\n".toByteArray()) }
                    }
                }
            }
        }
        return server.localPort
    }

    private fun MailViewModel.until(what: String, condition: (AddAccount) -> Boolean): AddAccount {
        val end = System.nanoTime() + 20_000_000_000
        while (state.value.adding?.let { !it.busy && condition(it) } != true) {
            check(System.nanoTime() < end) { "Waited for: $what. State: ${state.value.adding}" }
            shadowOf(Looper.getMainLooper()).idle()
            Thread.sleep(10)
        }
        return state.value.adding!!
    }

    @Test fun asksOnlyForTheAppPasswordAndChecksSendingToo() {
        var canSend = false
        val imap = serve("* OK [CAPABILITY IMAP4rev1] ready") { line ->
            val (tag, command) = line.split(" ", limit = 2)
            when {
                command.startsWith("LOGIN") && command != "LOGIN \"sam@gmail.com\" \"abcdefghijklmnop\"" -> "$tag NO Application-specific password required"
                command.startsWith("LIST") -> "* LIST () \"/\" INBOX\r\n$tag OK"
                command == "CAPABILITY" -> "* CAPABILITY IMAP4rev1\r\n$tag OK"
                else -> "$tag OK"
            }
        }
        val smtp = serve("220 ready") { line ->
            when (line.substringBefore(" ")) {
                "EHLO" -> "250-hello\r\n250 AUTH PLAIN"
                "AUTH" -> if (canSend) "235 ok" else "535 no"
                else -> "221 bye"
            }
        }
        val model = MailViewModel(ApplicationProvider.getApplicationContext(), Dispatchers.IO, {}, {}) { Mail.open(folder.root.resolve("mail.db").path, NoSecrets) }
        model.startAdding()
        model.edit { it.copy(address = " sam@gmail.com ") }
        model.nextStep()
        val found = model.until("Gmail is known") { it.step == 2 }
        assertEquals(AppPassword.Google, found.provider)
        assertEquals("sam@gmail.com", found.username)

        model.edit { it.copy(foundServer = "imap://127.0.0.1:$imap/?smtp=smtp%3A%2F%2F127.0.0.1%3A$smtp", password = "my normal password") }
        model.nextStep()
        model.until("normal password refused") { it.error is MailException.AuthFailed }
        model.edit { it.copy(password = "abcdefghijklmnop") }
        model.nextStep()
        model.until("sending refused") { it.error is MailException.AuthFailed && it.step == 2 }
        canSend = true
        model.nextStep()
        val done = model.until("signed in") { it.step == 3 }
        assertEquals(listOf("sam@gmail.com"), done.found.map { it.name })
        assertEquals("Gmail", done.name)
    }
}
