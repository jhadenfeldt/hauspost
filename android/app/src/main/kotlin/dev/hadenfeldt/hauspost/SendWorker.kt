package dev.hadenfeldt.hauspost

import android.content.Context
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.hauspost.MailException
import java.util.concurrent.TimeUnit

/** Sends waiting messages, and puts drafts on the server, when the app was closed or the phone was offline at the time. */
class SendWorker(context: Context, parameters: WorkerParameters) : CoroutineWorker(context, parameters) {
    override suspend fun doWork(): Result = withContext(Dispatchers.IO) {
        val app = applicationContext as App
        val more = try {
            app.mail.sendWaiting().also { app.notifier.update() } // says when one was refused
        } catch (_: MailException) {
            true
        }
        if (more) Result.retry() else Result.success()
    }

    companion object {
        /** The open app sends first. This comes later and finds nothing left to do. A [draft] does not put off a message. */
        fun schedule(context: Context, delayMillis: Long, draft: Boolean = false) {
            val request = OneTimeWorkRequestBuilder<SendWorker>()
                .setInitialDelay(delayMillis + 3_000, TimeUnit.MILLISECONDS)
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
                .build()
            WorkManager.getInstance(context).enqueueUniqueWork(if (draft) "drafts" else "send", ExistingWorkPolicy.REPLACE, request)
        }
    }
}
