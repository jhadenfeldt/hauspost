package dev.hadenfeldt.hauspost

import android.app.ActivityManager
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.content.edit
import androidx.core.content.FileProvider
import androidx.core.content.getSystemService
import uniffi.hauspost.clearLog
import uniffi.hauspost.measure
import uniffi.hauspost.measured
import uniffi.hauspost.measurements
import uniffi.hauspost.Mail
import uniffi.hauspost.readLog
import uniffi.hauspost.startLog
import uniffi.hauspost.writeLog
import java.io.File
import java.text.DateFormat
import java.util.Date
import java.util.concurrent.ConcurrentHashMap

/**
 * What the app did, for finding faults. It stays on the phone until the user shares it. Never put
 * passwords, addresses or anything from a message in it.
 */
object Log {
    private var ready = false

    /** Whether the app measures how long things take. */
    @Volatile var measuring = false
        private set
    private val begun = ConcurrentHashMap<String, Long>()

    /** The mail engine writes into the same file. */
    fun start(context: Context) {
        startLog(File(context.filesDir, "log.txt").path)
        ready = true
        arrange(context)
        measure(measuring)
        val version = context.packageManager.getPackageInfo(context.packageName, 0).versionName
        write("---- Hauspost $version, Android ${Build.VERSION.RELEASE}, ${Build.MANUFACTURER} ${Build.MODEL}")
        write("new mail: ${Delivery.of(context)}, notifications allowed: ${Delivery.allowed(context)}, may run in the background: ${Delivery.unrestricted(context)}")
        lastEnd(context)
        val before = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, fault ->
            // Without the messages, which could quote mail.
            val causes = generateSequence(fault) { it.cause }.take(5)
            write("crash: " + causes.joinToString("\ncaused by ") { "${it.javaClass.name}\n" + it.stackTrace.take(25).joinToString("\n") { at -> "    $at" } })
            before?.uncaughtException(thread, fault)
        }
    }

    /** Android knows why it ended the app the last time. */
    private fun lastEnd(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        val end = context.getSystemService<ActivityManager>()?.getHistoricalProcessExitReasons(null, 0, 1)?.firstOrNull() ?: return
        write("the app last ended ${DateFormat.getDateTimeInstance().format(Date(end.timestamp))}: reason ${end.reason}, ${end.description}")
    }

    private fun settings(context: Context) = context.getSharedPreferences("log", Context.MODE_PRIVATE)

    fun arrange(context: Context) {
        measuring = settings(context).getBoolean("measuring", false)
    }

    fun measure(context: Context, on: Boolean) {
        settings(context).edit { putBoolean("measuring", on) }
        measuring = on
        begun.clear()
        measure(on)
    }

    /** The name must not say anything about the mail. */
    fun took(what: String, milliseconds: Long) {
        if (measuring) measured(what, milliseconds.coerceAtLeast(0).toUInt())
    }

    inline fun <T> timed(what: String, block: () -> T): T {
        val start = System.nanoTime()
        try {
            return block()
        } finally {
            took(what, (System.nanoTime() - start) / 1_000_000)
        }
    }

    /** For what ends somewhere else, like a tap whose result is on screen later. */
    fun begin(what: String) {
        if (measuring) begun[what] = System.nanoTime()
    }

    fun end(what: String) {
        begun.remove(what)?.let { took(what, (System.nanoTime() - it) / 1_000_000) }
    }

    /** What was measured, and how much mail there is, which explains much of it. */
    fun measurements(mail: Mail): String = if (measuring) "\n${mail.sizes()}${measurements()}" else ""

    fun write(text: String) {
        if (ready) writeLog(text)
    }

    fun read(): String = readLog()

    fun clear() = clearLog()

    /** Lets the user pick where the log goes. */
    fun share(context: Context, text: String) {
        val file = File(context.cacheDir, "log/hauspost-log.txt").apply { parentFile?.mkdirs() }
        file.writeText(text)
        val send = Intent(Intent.ACTION_SEND).setType("text/plain")
            .putExtra(Intent.EXTRA_STREAM, FileProvider.getUriForFile(context, "${context.packageName}.log", file))
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        context.startActivity(Intent.createChooser(send, null))
    }
}
