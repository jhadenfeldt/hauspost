package io.github.jhadenfeldt.hauspost

import android.app.Application
import uniffi.hauspost.Mail

class App : Application() {
    /** Opened on first use, which must be on a background thread. */
    val mail: Mail by lazy { Mail.open(getDatabasePath("mail.db").apply { parentFile?.mkdirs() }.path, KeystoreSecrets(this)) }
}
