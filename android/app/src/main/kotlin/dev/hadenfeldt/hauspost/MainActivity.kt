package dev.hadenfeldt.hauspost

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import dev.hadenfeldt.hauspost.ui.HauspostApp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.time.Duration.Companion.minutes

class MainActivity : ComponentActivity() {
    private val model: MailViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContent { HauspostApp(model) }
        // Not again when the screen was turned, or when the app is opened from the list of recent ones.
        if (savedInstanceState == null && intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0) openConversation(intent)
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
        openConversation(intent)
    }

    private fun openConversation(intent: Intent) {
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
