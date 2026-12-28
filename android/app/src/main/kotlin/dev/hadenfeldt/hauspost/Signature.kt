package dev.hadenfeldt.hauspost

import uniffi.hauspost.Account
import uniffi.hauspost.Draft
import uniffi.hauspost.Sender

/** Where the signature begins in the text of a draft, or its end when it has none. The core puts it there. */
fun Draft.beforeSignature(accounts: List<Account>): Int {
    val end = accounts.signatureOf(account)
    return if (end.isNotEmpty() && body.endsWith(end)) body.length - end.length else body.length
}

/** The same draft from another address, with the signature that belongs to it. One that was changed or removed stays that way. */
fun Draft.sentBy(sender: Sender, accounts: List<Account>): Draft {
    val before = accounts.signatureOf(account)
    val signed = before.isEmpty() || body.endsWith(before)
    val text = if (signed && sender.account != account) body.removeSuffix(before) + accounts.signatureOf(sender.account) else body
    // The other signature does not get the formatting of the old one.
    val kept = (if (text == body) body.length else body.length - before.length).toUInt()
    return copy(
        account = sender.account, identity = sender.identity, body = text,
        styles = styles.filter { it.start < kept }.map { it.copy(end = minOf(it.end, kept)) },
    )
}

private fun List<Account>.signatureOf(account: Long) = firstOrNull { it.id == account }?.signature.orEmpty().let { if (it.isEmpty()) "" else "\n\n$it" }
