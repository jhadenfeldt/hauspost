package dev.hadenfeldt.hauspost

import android.app.Application
import dev.hadenfeldt.hauspost.ui.Graphite
import dev.hadenfeldt.hauspost.ui.Light
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.hauspost.ImportedServer
import java.io.IOException

/** What SettingsExporter of Thunderbird for Android writes, shortened. */
internal fun settingsFile(vararg accounts: String) = """<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>
<k9settings version="110" format="1">
  <global><value key="theme">DARK</value></global>
  <accounts>${accounts.joinToString("")}</accounts>
</k9settings>"""

internal fun settingsAccount(name: String, address: String, username: String, host: String) = """
    <account uuid="6f0fd3b8-93a5-4a1c-8a0b-d2d0ba5f3b1e">
      <name>$name</name>
      <incoming-server type="IMAP">
        <host>$host</host><port>993</port>
        <connection-security>SSL_TLS_REQUIRED</connection-security>
        <authentication-type>PLAIN</authentication-type>
        <username>$username</username>
        <extra><value key="autoDetectNamespace">true</value></extra>
      </incoming-server>
      <outgoing-server type="SMTP">
        <host>smtp.other.example</host><port>587</port>
        <connection-security>STARTTLS_REQUIRED</connection-security>
        <username>smtp-user</username>
      </outgoing-server>
      <settings><value key="chipColor">#ff6d00</value><value key="signatureBeforeQuotedText">false</value></settings>
      <identities>
        <identity><name>Alex</name><email>$address</email><description>Main</description>
          <settings><value key="signature">Alex &amp; Co</value></settings></identity>
        <identity><name>Alex</name><email>second@hollis.example</email></identity>
      </identities>
      <folders><folder name="INBOX"><value key="visible">true</value></folder></folders>
    </account>"""

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], application = Application::class)
class SettingsFileTest {
    private fun read(text: String) = readSettingsFile(text.byteInputStream())

    @Test fun readsAccounts() {
        val home = settingsAccount("Büro &amp; Home", "alex@hollis.example", "alex", "mail.hollis.example")
        val bare = "<account uuid=\"2\"><incoming-server type=\"POP3\"><username>sam@garden.example</username></incoming-server></account>"
        val plain = home.replace("SSL_TLS_REQUIRED", "NONE")
        val useless = "<account uuid=\"3\"><name>Nothing</name></account>"
        val incoming = ImportedServer("mail.hollis.example", 993u, false, "alex")
        val outgoing = ImportedServer("smtp.other.example", 587u, true, "smtp-user")
        assertEquals(
            listOf(
                Imported("Büro & Home", "alex@hollis.example", "alex", "mail.hollis.example", 0xff6d00, incoming = incoming, outgoing = outgoing),
                Imported("sam@garden.example", "sam@garden.example", "sam@garden.example", null, null),
                Imported("Büro & Home", "alex@hollis.example", "alex", "mail.hollis.example", 0xff6d00, outgoing = outgoing),
            ),
            read(settingsFile(home, bare, plain, useless)),
        )
        assertEquals(emptyList<Imported>(), read(settingsFile()))
    }

    @Test fun refusesOtherFiles() {
        for (text in listOf("", "hello", "<html><body/></html>", "<k9settings><accounts>", "\u0000\u0001PK")) {
            assertThrows(text, IOException::class.java) { read(text) }
        }
    }

    @Test fun picksColors() {
        fun free(wanted: Int?, vararg used: Int) = AccountColor.entries[AccountColor.free(wanted, used.toList())]
        assertEquals(AccountColor.Orange, free(0xff6d00, 0))
        assertEquals(AccountColor.Blue, free(0xff6d00, 1)) // taken
        assertEquals(AccountColor.Orange, free(0xff6d00, *AccountColor.entries.indices.toList().toIntArray())) // all are taken
        assertEquals(AccountColor.Red, free(0xff0011)) // nearest across zero
        assertEquals(AccountColor.Gray, free(0x808080))
        assertEquals(AccountColor.Teal, free(null, 0, 1, 3))
        assertEquals(AccountColor.entries.size, Graphite.accounts.size)
        assertEquals(AccountColor.entries.size, Light.accounts.size)
    }
}
