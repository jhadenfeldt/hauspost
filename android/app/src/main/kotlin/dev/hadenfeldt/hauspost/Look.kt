package dev.hadenfeldt.hauspost

import android.content.Context
import android.os.Build
import androidx.core.content.edit

/** The colors of the app. Each one has a light and a dark form. */
enum class Theme {
    /** Takes them from the wallpaper. */
    MaterialYou,
    Graphite,
    Paper,
    Fjord,
    Moss,
    Plum,
    Postgelb,
    HighContrast;

    companion object {
        /** Those that this phone has. Colors from the wallpaper came with Android 12. */
        val here get() = entries.filter { it != MaterialYou || Build.VERSION.SDK_INT >= Build.VERSION_CODES.S }
    }
}

enum class Brightness { System, Light, Dark }

data class Look(
    val theme: Theme = Theme.Graphite,
    val brightness: Brightness = Brightness.System,
    /** Black instead of dark grey, whenever it is dark. */
    val black: Boolean = false,
) {
    fun save(context: Context) = settings(context).edit {
        putString("theme", theme.name)
        putString("brightness", brightness.name)
        putBoolean("black", black)
    }

    companion object {
        private fun settings(context: Context) = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

        fun of(context: Context): Look {
            val saved = settings(context)
            val usual = Look()
            return Look(
                Theme.here.find { it.name == saved.getString("theme", null) } ?: usual.theme,
                Brightness.entries.find { it.name == saved.getString("brightness", null) } ?: usual.brightness,
                saved.getBoolean("black", usual.black),
            )
        }
    }
}
