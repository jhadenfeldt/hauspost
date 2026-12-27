package dev.hadenfeldt.hauspost

import android.animation.ValueAnimator
import android.app.Activity
import android.os.Build
import android.view.animation.AccelerateInterpolator
import android.window.SplashScreen
import android.window.SplashScreenView
import androidx.annotation.RequiresApi
import androidx.core.animation.doOnEnd
import java.time.Duration
import java.time.Instant

/**
 * The start of the app. From Android 12 on, Android shows the logo while the app loads, and moves it by itself, so
 * that it is smooth however much there is to do. Older versions go straight to the inbox.
 */
object Start {
    /** Longest wait for the mail, before the app shows without it. */
    const val WAIT = 1_500L

    /** In the colors of the app. Android remembers it for the next start. */
    fun follow(activity: Activity, look: Look) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) activity.splashScreen.setSplashScreenTheme(style(look))
    }

    /** Hands over what Android shows once the app has drawn something. Whoever takes it has to remove it. */
    @RequiresApi(Build.VERSION_CODES.S)
    fun whenDrawn(activity: Activity, take: (SplashScreenView) -> Unit) =
        activity.splashScreen.setOnExitAnimationListener(SplashScreen.OnExitAnimationListener(take))

    /** How much longer the logo moves, in milliseconds. */
    @RequiresApi(Build.VERSION_CODES.S)
    fun left(started: Instant?, takes: Duration?, now: Instant = Instant.now()): Long =
        if (started == null || takes == null) 0 else (takes - Duration.between(started, now)).toMillis().coerceIn(0, takes.toMillis().coerceAtLeast(0))

    /** Lets the logo go, and the app behind it come. */
    @RequiresApi(Build.VERSION_CODES.S)
    fun leave(shown: SplashScreenView) {
        val logo = shown.iconView
        if (logo == null || !ValueAnimator.areAnimatorsEnabled()) return shown.remove()
        val back = shown.background?.mutate()
        val fast = AccelerateInterpolator()
        ValueAnimator.ofFloat(0f, 1f).apply {
            duration = 240
            interpolator = null
            addUpdateListener {
                // The logo is on a surface of its own, which does not follow what is around it.
                val gone = fast.getInterpolation((it.animatedFraction / .75f).coerceAtMost(1f))
                logo.alpha = 1 - gone
                logo.scaleX = 1 + .12f * gone
                logo.scaleY = logo.scaleX
                back?.alpha = (255 * (1 - ((it.animatedFraction - .25f) / .75f).coerceAtLeast(0f))).toInt()
            }
            doOnEnd { shown.remove() }
        }.start()
    }

    fun style(look: Look): Int {
        fun pick(light: Int, dark: Int, black: Int, auto: Int, autoBlack: Int) = when (look.brightness) {
            Brightness.System -> if (look.black) autoBlack else auto
            Brightness.Light -> light
            Brightness.Dark -> if (look.black) black else dark
        }
        return when (look.theme) {
            Theme.MaterialYou -> pick(R.style.Theme_Hauspost_Start_MaterialYouLight, R.style.Theme_Hauspost_Start_MaterialYouDark, R.style.Theme_Hauspost_Start_MaterialYouBlack, R.style.Theme_Hauspost_Start_MaterialYouAuto, R.style.Theme_Hauspost_Start_MaterialYouAutoBlack)
            Theme.Graphite -> pick(R.style.Theme_Hauspost_Start_GraphiteLight, R.style.Theme_Hauspost_Start_GraphiteDark, R.style.Theme_Hauspost_Start_GraphiteBlack, R.style.Theme_Hauspost_Start_GraphiteAuto, R.style.Theme_Hauspost_Start_GraphiteAutoBlack)
            Theme.Paper -> pick(R.style.Theme_Hauspost_Start_PaperLight, R.style.Theme_Hauspost_Start_PaperDark, R.style.Theme_Hauspost_Start_PaperBlack, R.style.Theme_Hauspost_Start_PaperAuto, R.style.Theme_Hauspost_Start_PaperAutoBlack)
            Theme.Fjord -> pick(R.style.Theme_Hauspost_Start_FjordLight, R.style.Theme_Hauspost_Start_FjordDark, R.style.Theme_Hauspost_Start_FjordBlack, R.style.Theme_Hauspost_Start_FjordAuto, R.style.Theme_Hauspost_Start_FjordAutoBlack)
            Theme.Moss -> pick(R.style.Theme_Hauspost_Start_MossLight, R.style.Theme_Hauspost_Start_MossDark, R.style.Theme_Hauspost_Start_MossBlack, R.style.Theme_Hauspost_Start_MossAuto, R.style.Theme_Hauspost_Start_MossAutoBlack)
            Theme.Plum -> pick(R.style.Theme_Hauspost_Start_PlumLight, R.style.Theme_Hauspost_Start_PlumDark, R.style.Theme_Hauspost_Start_PlumBlack, R.style.Theme_Hauspost_Start_PlumAuto, R.style.Theme_Hauspost_Start_PlumAutoBlack)
            Theme.Postgelb -> pick(R.style.Theme_Hauspost_Start_PostgelbLight, R.style.Theme_Hauspost_Start_PostgelbDark, R.style.Theme_Hauspost_Start_PostgelbBlack, R.style.Theme_Hauspost_Start_PostgelbAuto, R.style.Theme_Hauspost_Start_PostgelbAutoBlack)
            Theme.HighContrast -> pick(R.style.Theme_Hauspost_Start_HighContrastLight, R.style.Theme_Hauspost_Start_HighContrastDark, R.style.Theme_Hauspost_Start_HighContrastBlack, R.style.Theme_Hauspost_Start_HighContrastAuto, R.style.Theme_Hauspost_Start_HighContrastAutoBlack)
        }
    }
}
