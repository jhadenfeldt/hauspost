package io.github.jhadenfeldt.hauspost.ui

import android.content.Context
import android.text.format.DateFormat
import io.github.jhadenfeldt.hauspost.R
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

private fun format(skeleton: String) = DateTimeFormatter.ofPattern(DateFormat.getBestDateTimePattern(Locale.getDefault(), skeleton))

/** 9:42 today, then Yesterday, then a date. */
fun shortTime(context: Context, seconds: Long, today: LocalDate = LocalDate.now()): String {
    val time = Instant.ofEpochSecond(seconds).atZone(ZoneId.systemDefault())
    val day = time.toLocalDate()
    return when {
        day == today -> time.format(format(if (DateFormat.is24HourFormat(context)) "Hm" else "hm"))
        day == today.minusDays(1) -> context.getString(R.string.yesterday)
        day.year == today.year -> time.format(format("dMMM"))
        else -> time.format(format("dMMMy"))
    }
}
