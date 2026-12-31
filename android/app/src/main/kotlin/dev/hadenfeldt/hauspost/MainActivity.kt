package dev.hadenfeldt.hauspost

import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.flow.first
import android.os.Build
import android.animation.ValueAnimator
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.view.FrameMetrics
import android.view.Window
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import dev.hadenfeldt.hauspost.ui.HauspostApp
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlin.time.Duration.Companion.minutes

/** Where frames are counted, away from the thread that draws them. */
private val background by lazy { Handler(HandlerThread("frames").apply { start() }.looper) }

class MainActivity : ComponentActivity() {
    private val model: MailViewModel by viewModels()

    /** From when Android begins with a frame until it is on screen. More than 16 ms can be seen as a stutter. */
    private val frames = Window.OnFrameMetricsAvailableListener { _, frame, _ ->
        Log.took("draw one frame", frame.getMetric(FrameMetrics.TOTAL_DURATION) / 1_000_000)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) Start.whenDrawn(this) { shown ->
            lifecycleScope.launch {
                withTimeoutOrNull(Start.WAIT) { model.state.first { it.ready } }
                // Mail that was tapped on, and what is shared, come without a show.
                if (intent.action != Intent.ACTION_MAIN) return@launch shown.remove()
                if (ValueAnimator.areAnimatorsEnabled()) delay(Start.left(shown.iconAnimationStart, shown.iconAnimationDuration))
                Start.leave(shown)
            }
        }
        setContent { HauspostApp(model) }
        lifecycleScope.launch { model.state.map { it.look }.distinctUntilChanged().collect { Start.follow(this@MainActivity, it) } }
        // Not again when the screen was turned, or when the app is opened from the list of recent ones.
        if (savedInstanceState == null && intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0) handle(intent)
        lifecycleScope.launch {
            var watching = false
            model.state.map { it.measuring }.distinctUntilChanged().collect { on ->
                if (on) window.addOnFrameMetricsAvailableListener(frames, background) else if (watching) window.removeOnFrameMetricsAvailableListener(frames)
                watching = on
            }
        }
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) { (application as App).changes.collect { model.showChanges() } }
        }
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                while (true) {
                    model.syncAll()
                    delay(1.minutes)
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    private fun handle(intent: Intent) {
        if (intent.action == Intent.ACTION_VIEW && intent.data?.scheme == packageName) return model.finishInBrowser(intent.dataString.orEmpty())
        Shared.from(intent)?.let { return model.share(it) }
        Notifier.conversation(intent.data)?.let { (account, thread) -> model.openFromNotification(account, thread) }
    }

    override fun onStart() {
        super.onStart()
        (application as App).setVisible(true)
        Delivery.arrange(this)
        model.readContacts()
    }

    override fun onStop() {
        super.onStop()
        (application as App).setVisible(false)
        model.saveDraftNow()
    }
}
