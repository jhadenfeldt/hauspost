package dev.hadenfeldt.hauspost

import android.Manifest
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.PowerManager
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.edit
import androidx.core.content.getSystemService
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.hauspost.MailException
import java.util.concurrent.TimeUnit

/** How soon the user hears of new mail. */
enum class Delivery {
    /** The server reports it on a connection that [PushService] keeps open. */
    Instant,
    /** Android looks every now and then. */
    Regular,
    Off;

    companion object {
        private const val CHOICE = "delivery"
        private const val ASKED = "asked"
        private const val ONLY_PRIMARY = "only_primary"
        private const val ONLY_PRIORITY = "only_priority"

        private fun settings(context: Context) = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

        fun of(context: Context) = settings(context).getString(CHOICE, null).let { name -> entries.find { it.name == name } } ?: Regular

        fun choose(context: Context, delivery: Delivery) = settings(context).edit { putString(CHOICE, delivery.name) }

        /** Whether mail in Updates and Promotions arrives without a notification. */
        fun onlyPrimary(context: Context) = settings(context).getBoolean(ONLY_PRIMARY, true)

        fun setOnlyPrimary(context: Context, on: Boolean) = settings(context).edit { putBoolean(ONLY_PRIMARY, on) }

        /** Whether mail in Other arrives without a notification. */
        fun onlyPriority(context: Context) = settings(context).getBoolean(ONLY_PRIORITY, false)

        fun setOnlyPriority(context: Context, on: Boolean) = settings(context).edit { putBoolean(ONLY_PRIORITY, on) }

        /** Starts or stops the background work, as chosen. Doing it again does no harm. */
        fun arrange(context: Context) {
            val delivery = of(context)
            CheckWorker.repeat(context, delivery != Off)
            if (delivery == Instant) PushService.start(context) else PushService.stop(context)
        }

        fun allowed(context: Context) = NotificationManagerCompat.from(context).areNotificationsEnabled()

        /** Android would cut the open connection of an app under battery optimization while the phone sleeps. */
        fun unrestricted(context: Context) =
            context.getSystemService<PowerManager>()?.isIgnoringBatteryOptimizations(context.packageName) == true

        /** True once, when Android wants the user to be asked. After that, it is up to the settings. */
        fun shouldAsk(context: Context): Boolean {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU || of(context) == Off) return false
            if (context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) return false
            if (settings(context).getBoolean(ASKED, false)) return false
            settings(context).edit { putBoolean(ASKED, true) }
            return true
        }
    }
}

/** Looks for new mail in all accounts. */
class CheckWorker(context: Context, parameters: WorkerParameters) : CoroutineWorker(context, parameters) {
    override suspend fun doWork(): Result = withContext(Dispatchers.IO) {
        val app = applicationContext as App
        if (Delivery.of(app) == Delivery.Instant) PushService.start(app) // in case Android ended it
        val reached = try {
            app.check(app.mail.accounts().map { it.id })
        } catch (_: MailException) {
            false
        }
        Log.write("regular check, attempt ${runAttemptCount + 1}: ${if (reached) "done" else "a server was not reached"}")
        if (reached || runAttemptCount >= 3) Result.success() else Result.retry()
    }

    companion object {
        private val online = Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()

        fun repeat(context: Context, on: Boolean) {
            val work = WorkManager.getInstance(context)
            if (!on) {
                work.cancelUniqueWork("check")
                return
            }
            // 15 minutes is the shortest time Android allows.
            val request = PeriodicWorkRequestBuilder<CheckWorker>(15, TimeUnit.MINUTES).setConstraints(online)
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 1, TimeUnit.MINUTES).build()
            work.enqueueUniquePeriodicWork("check", ExistingPeriodicWorkPolicy.KEEP, request)
        }

        fun now(context: Context) {
            val request = OneTimeWorkRequestBuilder<CheckWorker>().setConstraints(online).build()
            WorkManager.getInstance(context).enqueueUniqueWork("check-now", ExistingWorkPolicy.APPEND_OR_REPLACE, request)
        }
    }
}

/** Goes on after the phone was restarted or the app was updated. */
class RestartReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_BOOT_COMPLETED || intent.action == Intent.ACTION_MY_PACKAGE_REPLACED) {
            Log.write("started by ${intent.action}")
            Delivery.arrange(context)
            with(Waker) { wake(context) } // Android has forgotten the time that was set
        }
    }
}
