package dev.hadenfeldt.hauspost

import android.util.Xml
import org.xmlpull.v1.XmlPullParser
import org.xmlpull.v1.XmlPullParserException
import uniffi.hauspost.ImportedServer
import java.io.IOException
import java.io.InputStream

/** An account from a settings file of K-9 Mail or Thunderbird. These files hold no passwords. */
data class Imported(
    val name: String,
    val address: String,
    val username: String,
    /** The IMAP or POP3 server. JMAP is often on the same one. */
    val host: String?,
    /** RGB. */
    val color: Int?,
    val selected: Boolean = true,
    /** It is in Hauspost already. */
    val known: Boolean = false,
    /** Null when it was POP3 or not encrypted. */
    val incoming: ImportedServer? = null,
    val outgoing: ImportedServer? = null,
)

/** Reads a `.k9s` file, which both apps write in the same format. Throws [IOException] for any other file. */
fun readSettingsFile(input: InputStream): List<Imported> {
    val accounts = mutableListOf<Imported>()
    val path = ArrayDeque<String>()
    var complete = false
    var values = mutableMapOf<String, String>()
    var key: String? = null
    try {
        val xml = Xml.newPullParser()
        xml.setInput(input, null)
        while (xml.next() != XmlPullParser.END_DOCUMENT) {
            when (xml.eventType) {
                XmlPullParser.START_TAG -> {
                    if (path.isEmpty() && xml.name != "k9settings") throw IOException("not a settings file")
                    path += xml.name
                    if (path.joinToString("/") == ACCOUNT) values = mutableMapOf()
                    key = xml.getAttributeValue(null, "key")
                    if (xml.name == INCOMING) xml.getAttributeValue(null, "type")?.let { values[TYPE] = it }
                }
                XmlPullParser.TEXT -> {
                    val place = path.joinToString("/").removePrefix("$ACCOUNT/") + key?.let { "#$it" }.orEmpty()
                    // The first identity is the main one, so later ones do not replace it.
                    if (place in WANTED && xml.text.isNotBlank()) values.putIfAbsent(place, xml.text.trim())
                }
                XmlPullParser.END_TAG -> {
                    if (path.joinToString("/") == ACCOUNT) account(values)?.let(accounts::add)
                    path.removeLastOrNull()
                    complete = path.isEmpty()
                    key = null
                }
            }
        }
    } catch (e: XmlPullParserException) {
        throw IOException(e)
    }
    if (!complete) throw IOException("the file is empty or cut off")
    return accounts
}

private const val ACCOUNT = "k9settings/accounts/account"
private const val NAME = "name"
private const val EMAIL = "identities/identity/email"
private const val INCOMING = "incoming-server"
private const val OUTGOING = "outgoing-server"
private const val TYPE = "$INCOMING/type"
private const val HOST = "$INCOMING/host"
private const val USERNAME = "$INCOMING/username"
private const val COLOR = "settings/value#chipColor"
private val WANTED = setOf(NAME, EMAIL, COLOR) +
    listOf(INCOMING, OUTGOING).flatMap { server -> listOf("host", "port", "connection-security", "username").map { "$server/$it" } }

private fun account(values: Map<String, String>): Imported? {
    val address = values[EMAIL] ?: values[USERNAME]?.takeIf { '@' in it } ?: return null
    return Imported(
        name = values[NAME] ?: address,
        address = address,
        username = values[USERNAME] ?: address,
        host = values[HOST],
        color = values[COLOR]?.removePrefix("#")?.toIntOrNull(16),
        incoming = if (values[TYPE] == "IMAP") server(values, INCOMING) else null,
        outgoing = server(values, OUTGOING),
    )
}

private fun server(values: Map<String, String>, kind: String): ImportedServer? {
    val starttls = when (values["$kind/connection-security"]) {
        "SSL_TLS_REQUIRED" -> false
        "STARTTLS_REQUIRED" -> true
        else -> return null
    }
    return ImportedServer(values["$kind/host"] ?: return null, values["$kind/port"]?.toUShortOrNull(), starttls, values["$kind/username"].orEmpty())
}
