package dev.hadenfeldt.hauspost

private val FROM = Regex("(?:^|\\s)from:", RegexOption.IGNORE_CASE)

/** What was typed so far after the last `from:` in a search, which can be nothing. Null when no sender is being typed. */
fun typedSender(text: String): String? {
    val rest = text.substring((FROM.findAll(text).lastOrNull() ?: return null).range.last + 1).trimStart()
    val inQuotes = rest.startsWith('"')
    val done = if (inQuotes) rest.indexOf('"', 1) > 0 else '@' in rest && rest.any { it.isWhitespace() }
    return if (done) null else rest.removePrefix("\"").trim()
}

/** The search with this sender in place of what was typed after the last `from:`. */
fun withSender(text: String, person: String): String {
    val from = FROM.findAll(text).lastOrNull() ?: return text
    return text.substring(0, from.range.last + 1) + bareAddress(person) + " "
}

/** The search without a `from:` at its end that says nothing yet. */
fun withoutEmptySender(text: String) = FROM.findAll(text).lastOrNull()?.takeIf { text.substring(it.range.last + 1).isBlank() }?.let { text.substring(0, it.range.first) } ?: text
