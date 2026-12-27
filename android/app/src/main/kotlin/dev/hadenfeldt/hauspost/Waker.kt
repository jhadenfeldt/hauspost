package dev.hadenfeldt.hauspost

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.content.getSystemService
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.time.Duration.Companion.seconds

/** Has Android start the app when a snoozed mail comes back or a message has to go out. */
object Waker {
    /** In milliseconds since 1970, or null when there is nothing to come. Takes the place of the time set before. */
    fun set(context: Context, at: Long?) {
        val alarms = context.getSystemService<AlarmManager>() ?: return
        val wake = PendingIntent.getBroadcast(
            context, 0, Intent(context, WakeReceiver::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        when {
            at == null -> alarms.cancel(wake)
            // On Android 12, the user can forbid it.
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && !alarms.canScheduleExactAlarms() -> alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, wake)
            else -> alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, wake)
        }
    }

    /** Android lets the app work for a moment, and use the network even while the phone sleeps. */
    fun BroadcastReceiver.wake(context: Context) {
        val app = context.applicationContext as App
        val done = goAsync()
        val work = app.scope.launch { app.wake() }
        app.scope.launch {
            withTimeoutOrNull(9.seconds) { work.join() }
            done.finish()
        }
    }
}

class WakeReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = with(Waker) { wake(context) }
}
