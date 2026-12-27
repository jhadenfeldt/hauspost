package dev.hadenfeldt.hauspost

import android.content.Intent
import android.net.Uri
import androidx.core.content.IntentCompat

/** What another app handed over to be sent. */
data class Shared(val to: String = "", val subject: String = "", val text: String = "", val files: List<Uri> = emptyList()) {
    companion object {
        /** Null when nothing is being shared. Any app can send this, so it may hold anything. */
        fun from(intent: Intent): Shared? = runCatching {
            val files = when (intent.action) {
                Intent.ACTION_SEND -> listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
                Intent.ACTION_SEND_MULTIPLE -> IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java).orEmpty().filterNotNull()
                else -> return null
            }
            fun text(name: String) = intent.getCharSequenceExtra(name)?.toString().orEmpty()
            val to = intent.getStringArrayExtra(Intent.EXTRA_EMAIL).orEmpty().filterNotNull().joinToString()
            Shared(to, text(Intent.EXTRA_SUBJECT).replace(Regex("\\s+"), " ").trim(), text(Intent.EXTRA_TEXT), files).takeIf { it != Shared() }
        }.getOrNull()
    }
}
