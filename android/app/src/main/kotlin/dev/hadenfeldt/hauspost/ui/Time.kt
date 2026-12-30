package dev.hadenfeldt.hauspost.ui

import android.content.Context
import android.text.format.DateFormat
import dev.hadenfeldt.hauspost.R
import java.time.DayOfWeek
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneId
import java.time.ZonedDateTime
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit
import java.time.temporal.TemporalAdjusters
import java.util.Locale

private fun format(skeleton: String) = DateTimeFormatter.ofPattern(DateFormat.getBestDateTimePattern(Locale.getDefault(), skeleton))

/** 9:42 today, then Tue for a week, then a date. */
fun shortTime(context: Context, seconds: Long, today: LocalDate = LocalDate.now()): String {
    val time = Instant.ofEpochSecond(seconds).atZone(ZoneId.systemDefault())
    val day = time.toLocalDate()
    return when {
        day == today -> time.format(format(if (DateFormat.is24HourFormat(context)) "Hm" else "hm"))
        day < today && day > today.minusDays(7) -> time.format(format("EEE"))
        day.year == today.year -> time.format(format("dMMM"))
        else -> time.format(format("dMMMy"))
    }
}

/** With the time of day: "Today, 9:42", "Yesterday, 16:20" and then a date. */
fun longTime(context: Context, seconds: Long, today: LocalDate = LocalDate.now()): String {
    val time = Instant.ofEpochSecond(seconds).atZone(ZoneId.systemDefault())
    val day = when (time.toLocalDate()) {
        today -> context.getString(R.string.today)
        today.minusDays(1) -> context.getString(R.string.yesterday)
        else -> time.format(format(if (time.year == today.year) "dMMM" else "dMMMy"))
    }
    return context.getString(R.string.day_and_time, day, time.format(format(if (DateFormat.is24HourFormat(context)) "Hm" else "hm")))
}

/** When something will happen: 15:00 today, then "tomorrow, 8:00", "Mon, 8:00" within a week, and later a date and time. */
fun dueTime(context: Context, millis: Long, today: LocalDate = LocalDate.now()): String {
    val due = Instant.ofEpochMilli(millis).atZone(ZoneId.systemDefault())
    val time = due.format(format(if (DateFormat.is24HourFormat(context)) "Hm" else "hm"))
    val day = when (ChronoUnit.DAYS.between(today, due.toLocalDate())) {
        in Long.MIN_VALUE..0 -> return time
        1L -> context.getString(R.string.tomorrow)
        in 2..6 -> due.format(format("EEE"))
        else -> due.format(format(if (due.year == today.year) "EEEdMMM" else "dMMMy"))
    }
    return context.getString(R.string.day_and_time, day, time)
}

/** Times to put something off to, with their names. In milliseconds since 1970. */
fun timesToChoose(now: ZonedDateTime = ZonedDateTime.now()): List<Pair<Int, Long>> = buildList {
    val morning = LocalTime.of(8, 0)
    val tomorrow = now.toLocalDate().plusDays(1)
    val monday = now.toLocalDate().with(TemporalAdjusters.next(DayOfWeek.MONDAY))
    // In the evening there is not much left of the day.
    if (now.hour < 19) add(R.string.later_today to now.plusHours(3).truncatedTo(ChronoUnit.HOURS))
    add(R.string.tomorrow_morning to tomorrow.atTime(morning).atZone(now.zone))
    if (monday != tomorrow) add(R.string.monday_morning to monday.atTime(morning).atZone(now.zone))
}.map { (name, at) -> name to at.toInstant().toEpochMilli() }
