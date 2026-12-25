package io.github.jhadenfeldt.hauspost

import android.app.Application
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import kotlinx.coroutines.Dispatchers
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
import uniffi.hauspost.Mail
import uniffi.hauspost.MailException
import uniffi.hauspost.Secrets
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

    private fun jmap(calls: String): String {
        val call = URI("$server/jmap").toURL().openConnection() as HttpURLConnection
        call.setRequestProperty("Authorization", "Basic " + Base64.getEncoder().encodeToString("bob@example.org:hauspost-bob-pw".toByteArray()))
        call.setRequestProperty("Content-Type", "application/json")
        call.doOutput = true
        call.outputStream.use { it.write("""{"using":["urn:ietf:params:jmap:core","urn:ietf:params:jmap:mail"],"methodCalls":[$calls]}""".toByteArray()) }
        return call.inputStream.reader().readText()
    }

    private fun MailViewModel.until(what: String, condition: (UiState) -> Boolean): UiState {
        val end = System.nanoTime() + 20_000_000_000
        while (!condition(state.value)) {
            check(System.nanoTime() < end) { "Waited for: $what. State: ${state.value}" }
            shadowOf(Looper.getMainLooper()).idle()
            Thread.sleep(10)
        }
        return state.value
    }

    @Test fun addReadArchiveAndUndo() {
        assumeTrue(server.isNotEmpty())
        val boxes = org.json.JSONObject(jmap("""["Mailbox/get",{"accountId":"${account()}"},"0"]""")).getJSONArray("methodResponses").getJSONArray(0).getJSONObject(1).getJSONArray("list")
        val inbox = (0..<boxes.length()).map(boxes::getJSONObject).first { it.optString("role") == "inbox" }.getString("id")
        jmap("""["Email/query",{"accountId":"${account()}"},"0"],["Email/set",{"accountId":"${account()}","#destroy":{"resultOf":"0","name":"Email/query","path":"/ids"}},"1"]""")
        jmap("""["Email/set",{"accountId":"${account()}","create":{"m":{"mailboxIds":{"$inbox":true},"subject":"Grüße","from":[{"email":"nora@example.net"}],"bodyStructure":{"type":"text/plain","partId":"1"},"bodyValues":{"1":{"value":"Schöne Feiertage"}}}}},"0"]""")

        val secrets = Memory()
        val model = MailViewModel(ApplicationProvider.getApplicationContext(), Dispatchers.IO) { Mail.open(folder.root.resolve("mail.db").path, secrets) }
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
        assertEquals(listOf("nora@example.net", "Grüße", "Schöne Feiertage"), listOf(row.sender, row.subject, row.preview))
        model.open(row)
        val open = model.until("text") { it.open?.messages?.singleOrNull()?.loaded == true && it.seen.size == 1 }
        assertEquals("Schöne Feiertage", open.open!!.messages.single().text)

        model.archive(row.account, row.thread)
        val toast = model.until("archived") { it.toast != null && it.seen.isEmpty() && it.open == null }.toast!!
        model.undo(toast)
        model.until("back again") { it.seen.size == 1 && it.toast == null }

        model.removeAccount(row.account)
        model.until("removed") { it.accounts.isEmpty() }
        assertTrue(secrets.saved.isEmpty())
    }

    private fun account(): String {
        val call = URI("$server/jmap/session").toURL().openConnection() as HttpURLConnection
        call.setRequestProperty("Authorization", "Basic " + Base64.getEncoder().encodeToString("bob@example.org:hauspost-bob-pw".toByteArray()))
        return org.json.JSONObject(call.inputStream.reader().readText()).getJSONObject("accounts").keys().next()
    }
}
