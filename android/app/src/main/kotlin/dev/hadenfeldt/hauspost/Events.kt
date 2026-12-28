package dev.hadenfeldt.hauspost

import android.content.Context
import android.content.Intent
import android.provider.CalendarContract
import android.text.format.DateUtils
import android.text.format.DateUtils.FORMAT_SHOW_DATE
import android.text.format.DateUtils.FORMAT_SHOW_TIME
import android.text.format.DateUtils.FORMAT_SHOW_WEEKDAY
import android.text.format.DateUtils.FORMAT_SHOW_YEAR
import uniffi.hauspost.Invitation
import java.time.Instant
import java.time.ZoneId
import java.util.Formatter
import java.util.Locale

/** Such as "Tuesday, January 5, 2027, 10:00 – 11:30", where the phone is. */
fun eventTime(context: Context, event: Invitation): String {
    val zone = if (event.allDay) "UTC" else ZoneId.systemDefault().id
    val year = Instant.ofEpochMilli(event.start).atZone(ZoneId.of(zone)).year
    val what = FORMAT_SHOW_DATE or FORMAT_SHOW_WEEKDAY or (if (event.allDay) 0 else FORMAT_SHOW_TIME) or
        (if (year == Instant.now().atZone(ZoneId.of(zone)).year) 0 else FORMAT_SHOW_YEAR)
    return DateUtils.formatDateRange(context, Formatter(StringBuilder(), Locale.getDefault()), event.start, event.end, what, zone).toString()
}

/** How it repeats, in a few words. Null if it does not. */
fun eventRule(context: Context, event: Invitation): String? {
    if (event.rule.isEmpty()) return null
    val parts = event.rule.uppercase().split(';').associate { it.substringBefore('=') to it.substringAfter('=', "") }
    // "Every week" would not be all of it for two days a week.
    val simple = (parts["INTERVAL"] ?: "1") == "1" && ',' !in parts["BYDAY"].orEmpty()
    return context.getString(
        when (parts["FREQ"].takeIf { simple }) {
            "DAILY" -> R.string.repeats_daily
            "WEEKLY" -> R.string.repeats_weekly
            "MONTHLY" -> R.string.repeats_monthly
            "YEARLY" -> R.string.repeats_yearly
            else -> R.string.repeats
        },
    )
}

/** Opens the calendar app with the event filled in, where the user saves it. This needs no permission. */
fun addToCalendar(event: Invitation) = Intent(Intent.ACTION_INSERT, CalendarContract.Events.CONTENT_URI)
    .putExtra(CalendarContract.EXTRA_EVENT_BEGIN_TIME, event.start).putExtra(CalendarContract.EXTRA_EVENT_END_TIME, event.end)
    .putExtra(CalendarContract.EXTRA_EVENT_ALL_DAY, event.allDay)
    .putExtra(CalendarContract.Events.TITLE, event.title).putExtra(CalendarContract.Events.EVENT_LOCATION, event.place)
    // Descriptions can be long, and an intent cannot.
    .putExtra(CalendarContract.Events.DESCRIPTION, event.notes.take(10_000))
    .apply { if (event.rule.isNotEmpty()) putExtra(CalendarContract.Events.RRULE, event.rule) }
