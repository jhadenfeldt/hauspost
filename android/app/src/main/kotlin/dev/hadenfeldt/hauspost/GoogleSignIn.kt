package dev.hadenfeldt.hauspost

import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.core.content.edit
import androidx.core.net.toUri
import org.json.JSONObject
import uniffi.hauspost.BrowserSignIn
import uniffi.hauspost.startGoogle

/**
 * Signing in on Google's own page, in the user's browser. The app never sees the password.
 *
 * Android may close the app while the browser is open, so what is needed afterwards is stored.
 */
object GoogleSignIn {
    /**
     * The name by which Google knows this app, from the Google Cloud console. It is not a secret. Google
     * only accepts it together with the name and the signature of this app.
     */
    private const val CLIENT = "535185052938-ke6ko8iglblorcc6agj9lalvu0vt58fp.apps.googleusercontent.com"
    private const val APP = "dev.hadenfeldt.hauspost"

    /** Empty in builds with another name, such as debug builds. Google would refuse them, so they only offer app passwords. */
    fun client(context: Context) = if (context.packageName == APP) CLIENT else ""

    class Pending(val started: BrowserSignIn, val address: String, val server: String, val again: Boolean)

    private fun saved(context: Context) = context.getSharedPreferences("sign_in", Context.MODE_PRIVATE)

    /** Google's page to open. */
    fun start(context: Context, client: String, address: String, server: String, again: Boolean): String {
        val started = startGoogle(client, "${context.packageName}:/google", address)
        save(context, Pending(started, address, server, again))
        return started.page
    }

    fun save(context: Context, pending: Pending) = pending.started.run {
        val all = mapOf(
            "page" to page, "state" to state, "verifier" to verifier, "client" to client, "redirect" to redirect, "tokens" to tokens,
            "address" to pending.address, "server" to pending.server, "again" to pending.again,
        )
        saved(context).edit { putString("pending", JSONObject(all).toString()) }
    }

    fun pending(context: Context): Pending? {
        val all = JSONObject(saved(context).getString("pending", null) ?: return null)
        fun get(name: String) = all.getString(name)
        return Pending(BrowserSignIn(get("page"), get("state"), get("verifier"), get("client"), get("redirect"), get("tokens")), get("address"), get("server"), all.getBoolean("again"))
    }

    fun forget(context: Context) = saved(context).edit { clear() }

    /** What was asked for, when this is the answer to it. Any app could send something here. */
    fun answered(context: Context, answer: String): Pending? {
        val uri = answer.toUri()
        val pending = pending(context) ?: return null
        val fits = uri.scheme == context.packageName && uri.isHierarchical && uri.getQueryParameter("state") == pending.started.state
        return pending.takeIf { fits }?.also { forget(context) }
    }

    /** Shows the page over the app where the browser can do that. It is still the browser, with its own sign-ins. */
    fun open(context: Context, page: String) {
        val over = Bundle().apply { putBinder("android.support.customtabs.extra.SESSION", null) }
        context.startActivity(Intent(Intent.ACTION_VIEW, page.toUri()).putExtras(over))
    }
}
