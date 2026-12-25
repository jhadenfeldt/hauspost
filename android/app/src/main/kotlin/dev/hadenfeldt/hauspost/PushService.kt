package dev.hadenfeldt.hauspost

import android.app.ForegroundServiceStartNotAllowedException
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import androidx.core.content.getSystemService
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.hauspost.Mail
import uniffi.hauspost.MailException

/**
 * Keeps a connection to each server open, on which it reports new mail. Android lets it run for
 * as long as it shows a notification of its own.
 */
class PushService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var watch: Watch? = null
    private var online = false

    private val network = object : ConnectivityManager.NetworkCallback() {
        // Connections do not survive a change of network.
        override fun onAvailable(network: Network) {
            Log.write("connection service: network available")
            online = true
            watch?.start()
        }

        override fun onLost(network: Network) {
            Log.write("connection service: network lost")
            online = false
            watch?.stop()
        }
    }

    override fun onBind(intent: Intent?) = null

    override fun onCreate() {
        super.onCreate()
        val app = application as App
        Log.write("connection service: created")
        watch = Watch({ app.mail }, scope, { awake(app) }, app::check, onNothing = ::stopSelf)
        getSystemService<ConnectivityManager>()?.registerDefaultNetworkCallback(network, Handler(Looper.getMainLooper()))
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        try {
            val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0
            ServiceCompat.startForeground(this, NOTIFICATION, notification(), type)
        } catch (e: IllegalStateException) {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || e !is ForegroundServiceStartNotAllowedException) throw e
            Log.write("connection service: Android does not allow it now")
            stopSelf() // the regular check tries again
            return START_NOT_STICKY
        }
        // Accounts may have been added or removed. Going online starts it too.
        if (online && intent?.action != KEEP) watch?.start()
        return START_STICKY
    }

    override fun onDestroy() {
        Log.write("connection service: ended")
        getSystemService<ConnectivityManager>()?.unregisterNetworkCallback(network)
        scope.cancel()
        super.onDestroy()
    }

    /** The phone may go back to sleep at any time after a packet woke it. */
    private fun awake(context: Context): PowerManager.WakeLock? =
        context.getSystemService<PowerManager>()?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "hauspost:mail")?.apply { acquire(60_000) }

    private fun notification() = NotificationCompat.Builder(this, CHANNEL)
        .also {
            val channel = NotificationChannel(CHANNEL, getString(R.string.push_channel), NotificationManager.IMPORTANCE_MIN)
            channel.setShowBadge(false)
            getSystemService<NotificationManager>()?.createNotificationChannel(channel)
        }
        .setSmallIcon(R.drawable.ic_notification)
        .setContentTitle(getString(R.string.push_title))
        .setContentText(getString(R.string.push_text))
        .setOngoing(true)
        .setContentIntent(PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE))
        .build()

    companion object {
        private const val CHANNEL = "connection"
        private const val NOTIFICATION = 2
        private const val KEEP = "keep"

        /** With [refresh], connects anew because the accounts have changed. */
        fun start(context: Context, refresh: Boolean = false) {
            val intent = Intent(context, PushService::class.java).setAction(if (refresh) null else KEEP)
            try {
                ContextCompat.startForegroundService(context, intent)
            } catch (e: IllegalStateException) {
                Log.write("connection service: Android does not allow starting it now")
                // Not allowed from the background right now. The regular check goes on.
                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || e !is ForegroundServiceStartNotAllowedException) throw e
            }
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, PushService::class.java))
        }
    }
}

/** Listens to the server of every login and calls [check] with its accounts when something changed. */
class Watch(
    private val mail: () -> Mail,
    private val scope: CoroutineScope,
    private val awake: () -> PowerManager.WakeLock?,
    private val check: (accounts: List<Long>) -> Unit,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val onNothing: () -> Unit = {},
) {
    private var job: Job? = null

    fun start() {
        stop()
        job = scope.launch {
            val logins = withContext(io) { mail().logins() }
            if (logins.isEmpty()) onNothing()
            logins.forEach { launch { listen(it) } }
        }
    }

    /** A call that is waiting for the server ends by itself later, and nothing comes of it. */
    fun stop() {
        job?.cancel()
        job = null
    }

    private suspend fun listen(accounts: List<Long>) {
        var wait = FIRST_WAIT
        while (true) {
            try {
                val listener = withContext(io) { mail().listen(accounts.first()) }
                fetch(accounts, awake()) // what came while there was no connection
                while (true) {
                    fetch(accounts, withContext(io) { listener.next(); awake() })
                    wait = FIRST_WAIT
                }
            } catch (_: MailException) {
                Log.write("connection service: connects again in ${wait / 1000} s")
                delay(wait)
                wait = (wait * 2).coerceAtMost(LONGEST_WAIT)
            }
        }
    }

    private suspend fun fetch(accounts: List<Long>, lock: PowerManager.WakeLock?) {
        try {
            withContext(io) { check(accounts) }
        } finally {
            if (lock?.isHeld == true) lock.release()
        }
    }

    private companion object {
        const val FIRST_WAIT = 5_000L
        const val LONGEST_WAIT = 15 * 60_000L
    }
}
