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

    /** Google's server for tokens, which also plays the part of the mail servers' only judge of them. */
    private fun tokens(answer: () -> String): String {
        val server = ServerSocket(0, 9, InetAddress.getByName("127.0.0.1"))
        thread(isDaemon = true) {
            while (true) server.accept().use {
                val lines = it.getInputStream().bufferedReader()
                var size = 0
                while (true) {
                    val line = lines.readLine()
                    if (line.startsWith("content-length:", ignoreCase = true)) size = line.substringAfter(':').trim().toInt()
                    if (line.isEmpty()) break
                }
                repeat(size) { lines.read() }
                val body = answer()
                it.getOutputStream().write("HTTP/1.1 200 OK\r\nContent-Length: ${body.length}\r\nConnection: close\r\n\r\n$body".toByteArray())
            }
        }
        return "http://127.0.0.1:${server.localPort}/token"
    }

    @Test fun signsInWithTheBrowser() {
        val imap = serve("* OK [CAPABILITY IMAP4rev1 SASL-IR AUTH=XOAUTH2] ready") { line ->
            val (tag, command) = line.split(" ", limit = 2)
            when {
                command.startsWith("AUTHENTICATE") -> if (command.startsWith("AUTHENTICATE XOAUTH2 ")) "$tag OK" else "$tag NO"
                command.startsWith("LIST") -> "* LIST () \"/\" INBOX\r\n$tag OK"
                command == "CAPABILITY" -> "* CAPABILITY IMAP4rev1\r\n$tag OK"
                else -> "$tag OK"
            }
        }
        val smtp = serve("220 ready") { line -> if (line.startsWith("EHLO")) "250-hello\r\n250 AUTH XOAUTH2" else if (line.startsWith("AUTH XOAUTH2 ")) "235 ok" else "221 bye" }
        val id = java.util.Base64.getUrlEncoder().withoutPadding().encodeToString("""{"email":"sam.real@gmail.com"}""".toByteArray())
        var scope = "openid"
        val tokens = tokens { """{"access_token":"a","expires_in":3599,"refresh_token":"r","id_token":"x.$id.y","scope":"$scope"}""" }
        val app = ApplicationProvider.getApplicationContext<Application>()
        val kept = mutableMapOf<String, String>()
        val secrets = object : Secrets {
            override fun load(key: String) = kept[key]
            override fun save(key: String, secret: String) { kept[key] = secret }
            override fun remove(key: String) { kept.remove(key) }
        }
        val mail = Mail.open(folder.root.resolve("browser.db").path, secrets)
        fun start() = MailViewModel(app, Dispatchers.IO, googleClient = "id-1") { mail }
        fun MailViewModel.browser(change: (GoogleSignIn.Pending) -> GoogleSignIn.Pending = { it }): (String) -> String {
            edit { it.copy(foundServer = "imaps://imap.gmail.com/") } // what comes back names the one of this test
            val page = android.net.Uri.parse(startInBrowser())
            assertEquals(listOf("accounts.google.com", "id-1", "${app.packageName}:/google"), listOf(page.host, page.getQueryParameter("client_id"), page.getQueryParameter("redirect_uri")))
            val asked = GoogleSignIn.pending(app)!!
            // The servers of this test, in place of Google's.
            GoogleSignIn.save(app, change(GoogleSignIn.Pending(asked.started.copy(tokens = tokens), asked.address, "imap://127.0.0.1:$imap/?smtp=smtp%3A%2F%2F127.0.0.1%3A$smtp", asked.again)))
            return { "${app.packageName}:/google?state=${page.getQueryParameter("state")}&$it" }
        }

        var model = start()
        model.startAdding()
        model.edit { it.copy(address = "sam@gmail.com") }
        model.nextStep()
        assertTrue(model.until("Gmail is known") { it.step == 2 }.inBrowser)

        // Anything can open the app with such an address. Only the answer to the question counts.
        var answer = model.browser()
        model.finishInBrowser("${app.packageName}:/google?state=guessed&code=1")
        model.finishInBrowser("nonsense")
        assertTrue(!model.state.value.adding!!.busy)
        model.finishInBrowser(answer("error=access_denied"))
        model.until("refused") { it.error is MailException.NotAllowed }
        // The box for the mail was left empty.
        answer = model.browser()
        model.finishInBrowser(answer("code=1"))
        model.until("only a part") { it.error is MailException.NotAllowed }

        // Android closes the app while the browser is open.
        scope = "openid https://mail.google.com/"
        answer = model.browser()
        model = start()
        model.finishInBrowser(answer("code=1"))
        val done = model.until("signed in") { it.step == 3 }
        assertEquals("sam.real@gmail.com" to "Gmail", done.address to done.name)
        model.nextStep()
        val end = System.nanoTime() + 20_000_000_000
        while (model.state.value.accounts.isEmpty() || model.state.value.adding != null) {
            check(System.nanoTime() < end) { "${model.state.value}" }
            shadowOf(Looper.getMainLooper()).idle()
            Thread.sleep(10)
        }
        val account = model.state.value.accounts.single()
        assertEquals("sam.real@gmail.com", account.username)
        assertTrue(kept.values.single().startsWith("oauth:"))

        // Signing in again changes nothing but the secret.
        kept.replaceAll { _, _ -> "old" }
        model.signInAgain(account)
        model.until("form") { it.step == 2 && it.again }
        answer = model.browser()
        model.finishInBrowser(answer("code=2"))
        while (model.state.value.adding != null) {
            check(System.nanoTime() < end) { "${model.state.value.adding}" }
            shadowOf(Looper.getMainLooper()).idle()
            Thread.sleep(10)
        }
        assertEquals(listOf(account.id), mail.accounts().map { it.id })
        assertTrue(kept.values.single().startsWith("oauth:"))
        assertEquals(null, GoogleSignIn.pending(app))
        assertEquals("", GoogleSignIn.client(app)) // a debug build, which Google does not know
    }
}
