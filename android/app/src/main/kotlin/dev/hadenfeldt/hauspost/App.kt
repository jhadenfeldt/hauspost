package dev.hadenfeldt.hauspost

import android.app.Application
import android.content.Context
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.launch
import uniffi.hauspost.Mail
import uniffi.hauspost.MailException
import uniffi.hauspost.Priority
import java.io.File

class App : Application() {
    /** Opened on first use, which must be on a background thread. */
    val mail: Mail by lazy { Mail.open(getDatabasePath("mail.db").apply { parentFile?.mkdirs() }.path, KeystoreSecrets(this)) }
    val priority by lazy { Priority(mail, priorityFolder(this).path) }
    val notifier by lazy { Notifier(this, mail) }

    /** For work that goes on when the screen that started it is gone. */
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /** Fires when mail was fetched in the background. */
    val changes = MutableSharedFlow<Unit>(extraBufferCapacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** Fetches these accounts and shows what is new. Returns false when some could not be reached. */
    fun check(accounts: List<Long>): Boolean {
        var reached = true
        for (account in accounts) {
            try {
                while (mail.sync(account)) Unit
            } catch (e: MailException) {
                // With a wrong password, trying again soon does not help. The app shows it when opened.
                if (e is MailException.Offline) reached = false
            }
        }
        sortByPriority()
        wake()
        return reached
    }

    /** Brings back snoozed mail, sends what is due, shows what is new, and sets the time to do this again. */
    fun wake() {
        try {
            mail.wake()
            val now = System.currentTimeMillis()
            if (mail.drafts().any { draft -> draft.sendAt?.let { it <= now } == true }) {
                SendWorker.schedule(this, 0) // goes on when this has no connection, or takes too long
                mail.sendWaiting()
            }
            Waker.set(this, mail.nextDue())
        } catch (e: MailException) {
            Log.write("waking up failed: ${e.javaClass.simpleName}")
        }
        notifier.update()
        changes.tryEmit(Unit)
    }

    /** Only the newest, because the phone may go back to sleep soon. The open app does the rest. */
    private fun sortByPriority() {
        try {
            if (priority.downloaded() != priority.size() || !priority.waiting()) return
            priority.sort(20u)
            priority.unload()
        } catch (e: MailException) {
            Log.write("priority: failed in the background: ${e.javaClass.simpleName}")
        }
    }

    override fun onCreate() {
        super.onCreate()
        scope.launch { Log.start(this@App) }
    }

    /** While the inbox is on screen, there is no need to notify of what is in it. */
    fun setVisible(visible: Boolean) {
        scope.launch { notifier.setVisible(visible) }
    }

    companion object {
        /** Not part of backups, because it can be downloaded again. */
        fun priorityFolder(context: Context): File = context.noBackupFilesDir.resolve("priority")
    }
}
