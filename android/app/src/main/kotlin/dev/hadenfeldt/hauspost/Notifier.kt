package dev.hadenfeldt.hauspost

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.core.app.NotificationCompat
import androidx.core.content.edit
import androidx.core.content.getSystemService
import kotlinx.coroutines.launch
import uniffi.hauspost.Account
import uniffi.hauspost.Category
import uniffi.hauspost.Mail
import uniffi.hauspost.MailException
import uniffi.hauspost.Notice

/** Shows new mail: one notification for each conversation, in a group for each account. */
class Notifier(private val context: Context, private val mail: Mail) {
    private val manager = checkNotNull(context.getSystemService<NotificationManager>())
    private var visible = false

    /** Makes the notifications match what is new. Also takes down what was read elsewhere. */
    @Synchronized
    fun update() {
        if (visible || Delivery.of(context) == Delivery.Off) mail.clearNotices()
        val accounts = mail.accounts()
        channels(accounts)
        val onlyPrimary = Delivery.onlyPrimary(context)
        val onlyPriority = Delivery.onlyPriority(context)
        val notices = mail.notices().filter {
            // What the model has not read could matter. What was snoozed, the user wants to hear of.
            it.isBack || (!onlyPrimary || it.category == Category.PRIMARY) && (!onlyPriority || it.priority != false)
        }
        Log.write("notifications: ${notices.size} new conversations, ${notices.count { it.alert }} of them to announce, app visible: $visible")
        val shown = manager.activeNotifications.filter { it.id == MAIL }.mapNotNull { it.tag }.toSet()
        val wanted = mutableSetOf<String>()
        for ((id, all) in notices.groupBy { it.account }) {
            val account = accounts.find { it.id == id } ?: continue // added a moment ago
            // Android allows an app only 50 at a time. The rest is in the number on the group.
            val some = all.take(MOST / accounts.size.coerceIn(1, MOST))
            for (notice in some) {
                val tag = tag(notice.account, notice.thread)
                wanted += tag
                if (notice.alert || tag !in shown) manager.notify(tag, MAIL, conversation(account, notice))
            }
            wanted += "$id"
            manager.notify("$id", MAIL, group(account, all))
        }
        (shown - wanted).forEach { manager.cancel(it, MAIL) }
        tellUnsent(accounts)
    }

    /** Says once that a message was not sent, because the user may have closed the app long ago. */
    private fun tellUnsent(accounts: List<Account>) {
        val unsent = mail.drafts().filter { it.error != null }
        val settings = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
        val told = settings.getStringSet(TOLD, null).orEmpty()
        val now = unsent.map { "${it.id}" }.toSet()
        if (now != told) settings.edit { putStringSet(TOLD, now) }
        if (unsent.isEmpty() || visible) return manager.cancel(UNSENT)
        val new = unsent.filter { "${it.id}" !in told }
        val account = accounts.find { it.id == new.firstOrNull()?.account } ?: return
        val title = context.resources.getQuantityString(R.plurals.messages_not_sent, unsent.size, unsent.size)
        val lines = new.joinToString("\n") { "${it.subject.ifBlank { context.getString(R.string.no_subject) }}: ${it.error}" }
        val plain = NotificationCompat.Builder(context, channel(account.id)).setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title).setCategory(NotificationCompat.CATEGORY_ERROR).setAutoCancel(true).setContentIntent(open(null))
        manager.notify(UNSENT, plain.setPublicVersion(plain.build()).setContentText(lines).setStyle(NotificationCompat.BigTextStyle().bigText(lines)).build())
    }

    @Synchronized
    fun setVisible(now: Boolean) {
        visible = now
        // Also when leaving: what arrived in the meantime was on screen.
        mail.clearNotices()
        update()
    }

    fun archive(account: Long, thread: String) = change(account, thread) { mail.archive(account, thread) }

    fun markSeen(account: Long, thread: String) = change(account, thread) { mail.markSeen(account, thread, true) }

    fun dismiss(account: Long, thread: String) = change(account, thread) {}

    private fun change(account: Long, thread: String, change: () -> Unit) {
        try {
            change()
            mail.clearNotice(account, thread)
        } catch (_: MailException) {
            // The mail stays in the inbox, and so does the notification.
        }
        update()
    }

    /** One channel for each account, so that Android's settings can give each its own sound, or none. */
    fun channels(accounts: List<Account>) {
        val wanted = accounts.map { NotificationChannel(channel(it.id), it.name, NotificationManager.IMPORTANCE_DEFAULT) }
        manager.createNotificationChannels(wanted)
        manager.notificationChannels.map { it.id }
            .filter { id -> id.startsWith(CHANNEL) && wanted.none { it.id == id } }
            .forEach(manager::deleteNotificationChannel)
    }

    private fun base(account: Account) = NotificationCompat.Builder(context, channel(account.id))
        .setSmallIcon(R.drawable.ic_notification)
        .setColor(AccountColor.entries[account.color.toInt() % AccountColor.entries.size].notification.toInt())
        .setSubText(account.name)
        .setGroup("${account.id}")
        .setGroupAlertBehavior(NotificationCompat.GROUP_ALERT_CHILDREN)
        .setCategory(NotificationCompat.CATEGORY_EMAIL)
        .setAutoCancel(true)

    private fun conversation(account: Account, notice: Notice): Notification {
        // Not for what may be spam, because anyone can write any address into a mail.
        val contact = if (notice.possibleSpam) null else Contacts.find(context, notice.address)
        val sender = contact?.first?.name ?: notice.sender
        val subject = notice.subject.ifBlank { context.getString(R.string.no_subject) }
        val title = if (notice.messages > 1u) "$sender  ${notice.messages}" else sender
        val preview = listOfNotNull(
            context.getString(R.string.possible_spam).takeIf { notice.possibleSpam },
            notice.preview.takeIf { it.isNotBlank() },
        ).joinToString(" · ")
        return base(account)
            .setContentTitle(title)
            .setLargeIcon(contact?.second)
            .setContentText(subject)
            .setStyle(NotificationCompat.BigTextStyle().bigText(if (preview.isEmpty()) subject else "$subject\n$preview"))
            .setWhen(notice.receivedAt * 1000).setShowWhen(true)
            .setSilent(!notice.alert)
            .setPublicVersion(locked(account, notice.messages.toInt()))
            .apply { if (notice.isBack) setSubText("${account.name} · ${context.getString(R.string.was_snoozed)}") }
            .setContentIntent(open(link(notice)))
            .setDeleteIntent(act(DISMISS, notice))
            .addAction(0, context.getString(R.string.archive), act(ARCHIVE, notice))
            .addAction(0, context.getString(R.string.mark_as_read), act(READ, notice))
            .build()
    }

    private fun group(account: Account, notices: List<Notice>): Notification {
        val lines = NotificationCompat.InboxStyle()
        notices.take(6).forEach { lines.addLine("${it.sender}  ${it.subject}") }
        val count = notices.sumOf { it.messages.toInt() }
        return base(account)
            .setContentTitle(context.resources.getQuantityString(R.plurals.new_messages, count, count))
            .setStyle(lines)
            .setNumber(count)
            .setGroupSummary(true)
            .setPublicVersion(locked(account, count))
            .setContentIntent(open(null))
            .build()
    }

    /** For a lock screen that hides private content. */
    private fun locked(account: Account, count: Int) =
        base(account).setContentTitle(context.resources.getQuantityString(R.plurals.new_messages, count, count)).build()

    private fun open(conversation: Uri?) = PendingIntent.getActivity(
        context, 0,
        Intent(context, MainActivity::class.java).setData(conversation)
            .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    private fun act(action: String, notice: Notice) = PendingIntent.getBroadcast(
        context, 0, Intent(context, NoticeReceiver::class.java).setAction(action).setData(link(notice)),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    companion object {
        const val ARCHIVE = "dev.hadenfeldt.hauspost.ARCHIVE"
        const val READ = "dev.hadenfeldt.hauspost.READ"
        const val DISMISS = "dev.hadenfeldt.hauspost.DISMISS"
        private const val CHANNEL = "account-"
        private const val MAIL = 1
        private const val UNSENT = 2
        private const val TOLD = "unsent_told"
        private const val MOST = 24

        fun channel(account: Long) = "$CHANNEL$account"

        private fun tag(account: Long, thread: String) = "$account/$thread"

        private fun link(notice: Notice): Uri =
            Uri.Builder().scheme("hauspost").authority("conversation").appendPath("${notice.account}").appendPath(notice.thread).build()

        /** The account and thread that a notification is about. */
        fun conversation(link: Uri?): Pair<Long, String>? {
            val path = link?.takeIf { it.scheme == "hauspost" }?.pathSegments?.takeIf { it.size == 2 } ?: return null
            return path[0].toLongOrNull()?.let { it to path[1] }
        }
    }
}

/** The buttons on a notification. */
class NoticeReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val (account, thread) = Notifier.conversation(intent.data) ?: return
        val app = context.applicationContext as App
        val done = goAsync()
        app.scope.launch {
            try {
                when (intent.action) {
                    Notifier.ARCHIVE -> app.notifier.archive(account, thread)
                    Notifier.READ -> app.notifier.markSeen(account, thread)
                    else -> app.notifier.dismiss(account, thread)
                }
                app.changes.tryEmit(Unit)
                if (intent.action != Notifier.DISMISS) CheckWorker.now(app) // tells the server
            } finally {
                done.finish()
            }
        }
    }
}
