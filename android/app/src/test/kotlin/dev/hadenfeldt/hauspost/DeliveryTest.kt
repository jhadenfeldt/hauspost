package dev.hadenfeldt.hauspost

import android.app.AlarmManager
import android.app.NotificationManager
import android.content.Intent
import androidx.test.core.app.ApplicationProvider
import androidx.work.Configuration
import androidx.work.WorkInfo
import androidx.work.WorkManager
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36], application = App::class)
class DeliveryTest {
    private val app = ApplicationProvider.getApplicationContext<App>().also {
        // On a phone, the library does this itself.
        if (!WorkManager.isInitialized()) WorkManager.initialize(it, Configuration.Builder().build())
    }

    private fun checks() = WorkManager.getInstance(app).getWorkInfosForUniqueWork("check").get().count { it.state != WorkInfo.State.CANCELLED }

    @Test fun arrangesWhatIsChosen() {
        assertEquals(Delivery.Regular, Delivery.of(app))
        Delivery.arrange(app)
        assertEquals(1, checks())
        assertNull(shadowOf(app).nextStartedService)

        Delivery.choose(app, Delivery.Instant)
        RestartReceiver().onReceive(app, Intent(Intent.ACTION_BOOT_COMPLETED))
        assertEquals(PushService::class.java.name, shadowOf(app).nextStartedService.component!!.className)
        assertEquals(1, checks()) // stays, in case the connection fails

        Delivery.choose(app, Delivery.Off)
        Delivery.arrange(app)
        assertEquals(0, checks())
        assertEquals(PushService::class.java.name, shadowOf(app).nextStoppedService.component!!.className)
    }

    @Test fun wakesAtTheTimeThatWasSet() {
        val alarms = shadowOf(app.getSystemService(AlarmManager::class.java))
        val at = System.currentTimeMillis() + 3_600_000
        Waker.set(app, at)
        Waker.set(app, at + 1)
        val alarm = alarms.scheduledAlarms.single()
        assertEquals(at + 1, alarm.triggerAtMs)
        assertTrue(alarm.isAllowWhileIdle)
        assertEquals(WakeReceiver::class.java.name, shadowOf(alarm.operation).savedIntent.component!!.className)
        Waker.set(app, null)
        assertEquals(0, alarms.scheduledAlarms.size)
    }

    @Test fun wakingUpWithNothingToDoSetsNoTime() {
        Waker.set(app, System.currentTimeMillis() + 3_600_000)
        app.wake()
        assertEquals(0, shadowOf(app.getSystemService(AlarmManager::class.java)).scheduledAlarms.size)
    }

    @Test fun theConnectionShowsItsOwnSilentNotification() {
        val service = Robolectric.buildService(PushService::class.java).create().startCommand(0, 1)
        val shadow = shadowOf(service.get())
        assertEquals("Waiting for new mail", shadow.lastForegroundNotification.extras.getString("android.title"))
        val channel = app.getSystemService(NotificationManager::class.java).getNotificationChannel(shadow.lastForegroundNotification.channelId)
        assertEquals(NotificationManager.IMPORTANCE_MIN, channel.importance)
        service.destroy()
    }
}
