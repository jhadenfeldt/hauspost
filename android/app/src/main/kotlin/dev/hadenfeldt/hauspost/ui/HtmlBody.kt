package dev.hadenfeldt.hauspost.ui

import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.Color
import android.view.ViewGroup
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import dev.hadenfeldt.hauspost.R
import kotlinx.coroutines.delay

private val REMOTE = Regex("(src|background)\\s*=\\s*[\"']?https?:|url\\(\\s*[\"']?https?:", RegexOption.IGNORE_CASE)

/** The sender's idea of the screen, which would keep a wide mail from being fitted to this one. */
private val VIEWPORT = Regex("<meta[^>]*viewport[^>]*>", RegexOption.IGNORE_CASE)

/** Much mail is made 600 pixels wide. This lets it wrap at a readable size. What cannot wrap makes the page zoom out, see [mailView]. */
private const val FIT = "img{max-width:100%;height:auto}table,div,section,p,h1,h2,h3{max-width:100%;min-width:0!important}" +
    "td,th{min-width:0!important}div{box-sizing:border-box}pre{white-space:pre-wrap}"

/**
 * The page shown for a message. The policy comes first, so it covers everything the sender wrote:
 * no scripts, forms, frames or fonts, and pictures only when the user asked for them.
 */
fun htmlPage(html: String, images: Boolean, dark: Boolean): String {
    val sources = if (images) "data: https: http:" else "data:"
    // Turns the page dark, then turns pictures back.
    val style = if (dark) "html{filter:invert(.89) hue-rotate(180deg);background:#fff}img{filter:invert(1) hue-rotate(180deg)}" else ""
    return """<!DOCTYPE html><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src $sources; form-action 'none'">""" +
        """<meta name="viewport" content="width=device-width"><style>body{margin:12px;font:16px/1.5 sans-serif;overflow-wrap:anywhere}$FIT$style</style>""" +
        html.replace(VIEWPORT, "")
}

/** Designed mail keeps its own colors on a white panel. A button darkens it. */
@Composable
fun HtmlBody(
    html: String,
    /** The user wants the pictures of this sender in every mail. */
    always: Boolean = false,
    /** Null when that cannot be chosen. */
    onAlways: ((Boolean) -> Unit)? = null,
) {
    val palette = LocalPalette.current
    var once by rememberSaveable { mutableStateOf(false) }
    val images = once || always
    var dark by rememberSaveable { mutableStateOf(false) }
    // An empty white panel would flash before the page is drawn. The delay is for a page that never says it is ready.
    var drawn by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { delay(1000); drawn = true }
    val alpha by animateFloatAsState(if (drawn) 1f else 0f, tween(150))
    Column {
        FlowRow {
            if (remember(html) { REMOTE.containsMatchIn(html) }) {
                if (!images) TextButton({ once = true }) { Text(stringResource(R.string.show_images)) }
                if (onAlways != null) TextButton({ once = false; onAlways(!always) }) {
                    Text(stringResource(if (always) R.string.images_not_always else R.string.images_always))
                }
            }
            if (palette.dark) TextButton({ dark = !dark }) { Text(stringResource(if (dark) R.string.lighten else R.string.darken)) }
        }
        AndroidView(
            factory = { context -> mailView(context) { drawn = true } },
            update = { view ->
                val page = htmlPage(html, images, dark)
                if (view.tag != page) {
                    view.tag = page
                    view.settings.blockNetworkLoads = !images
                    view.loadDataWithBaseURL(null, page, "text/html", "utf-8", null)
                }
            },
            onRelease = WebView::destroy,
            modifier = Modifier.fillMaxWidth().graphicsLayer { this.alpha = alpha }.clip(RoundedCornerShape(10.dp)),
        )
    }
}

@SuppressLint("SetJavaScriptEnabled") // it is turned off
private fun mailView(context: android.content.Context, onDrawn: () -> Unit) = WebView(context).apply {
    layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
    setBackgroundColor(Color.WHITE)
    settings.javaScriptEnabled = false
    // Zooms out until all of the page fits.
    settings.useWideViewPort = true
    settings.loadWithOverviewMode = true
    settings.blockNetworkLoads = true
    settings.allowFileAccess = false
    settings.allowContentAccess = false
    webViewClient = object : WebViewClient() {
        override fun onPageCommitVisible(view: WebView, url: String?) = onDrawn()

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            // Links open in the browser, and only when tapped. The message itself never navigates.
            if (request.hasGesture() && request.url.scheme?.lowercase() in setOf("http", "https", "mailto")) {
                try {
                    context.startActivity(Intent(Intent.ACTION_VIEW, request.url))
                } catch (_: ActivityNotFoundException) {
                }
            }
            return true
        }
    }
}
