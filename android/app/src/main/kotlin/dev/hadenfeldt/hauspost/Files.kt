package dev.hadenfeldt.hauspost

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import uniffi.hauspost.Attachment
import java.io.File
import java.io.IOException
import java.security.MessageDigest

/** Files that came with mail, kept for a while so that they open again without the network. */
object Files {
    private const val KEPT = 7 * 24 * 60 * 60 * 1000L

    private fun folder(context: Context) = context.cacheDir.resolve("files")

    /** Where this file is once it has been downloaded. Files of the same name must not meet. */
    fun place(context: Context, account: Long, message: String, index: Int, name: String): File {
        val key = MessageDigest.getInstance("SHA-256").digest("$account $message $index".toByteArray()).take(12).joinToString("") { "%02x".format(it) }
        return folder(context).resolve(key).apply { mkdirs() }.resolve(name)
    }

    fun forgetOld(context: Context) {
        folder(context).listFiles()?.filter { it.lastModified() < System.currentTimeMillis() - KEPT }?.forEach { it.deleteRecursively() }
    }

    fun forgetAll(context: Context) {
        folder(context).deleteRecursively()
    }

    /** What the sender says it is, unless that says nothing. */
    fun kind(attachment: Attachment): String {
        val vague = attachment.kind.isBlank() || '/' !in attachment.kind || attachment.kind == "application/octet-stream"
        val known = MimeTypeMap.getSingleton().getMimeTypeFromExtension(attachment.name.substringAfterLast('.', "").lowercase())
        return if (vague) known ?: "application/octet-stream" else attachment.kind
    }

    /** A file that the user picked. Its name stays known when the rest could not be read.
     * The copy is deleted after use, unless it is [kept]. */
    class Picked(val name: String, val kind: String, val copy: File?, val tooLarge: Boolean = false, val kept: Boolean = false)

    /** Makes a copy, because the app that has the file only lends it for a while. The caller deletes it. */
    fun take(context: Context, uri: Uri, most: Long): Picked {
        // It can come from any app. That must not make this one send its own files, such as the mail database.
        // Its FileProvider is fine: it only has the log and files from mail, which the user may well share back.
        if (uri.scheme != "content") return Picked("?", "", null)
        var name = uri.lastPathSegment.orEmpty().substringAfterLast('/')
        var kind = ""
        val copy = File.createTempFile("picked", null, context.cacheDir)
        try {
            context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                if (it.moveToFirst()) it.getString(0)?.takeIf(String::isNotBlank)?.let { given -> name = given }
            }
            kind = context.contentResolver.getType(uri).orEmpty()
            val from = context.contentResolver.openInputStream(uri) ?: throw IOException("nothing there")
            from.use {
                copy.outputStream().use { to ->
                    val part = ByteArray(64 * 1024)
                    var size = 0L
                    while (true) {
                        val count = it.read(part)
                        if (count < 0) return Picked(name, kind, copy)
                        size += count
                        if (size > most) break
                        to.write(part, 0, count)
                    }
                }
            }
            copy.delete()
            return Picked(name, kind, null, tooLarge = true)
        } catch (e: Exception) { // whatever goes wrong in the other app arrives here
            Log.write("a picked file could not be read: ${e.javaClass.simpleName}")
            copy.delete()
            return Picked(name, kind, null)
        }
    }

    /** Hands it to the app that opens such files. Returns false when there is none. */
    fun open(context: Context, file: File, kind: String): Boolean {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.log", file)
        return try {
            context.startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri, kind).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
            true
        } catch (_: ActivityNotFoundException) {
            false
        } catch (_: SecurityException) { // an app that says it opens them, but not for others
            false
        }
    }

    /** Copies it to where the user chose. Returns false when that failed, and then nothing is left there. */
    fun save(context: Context, file: File, to: Uri): Boolean = try {
        val out = context.contentResolver.openOutputStream(to, "wt") ?: throw IOException("no place")
        out.use { file.inputStream().use { from -> from.copyTo(it) } }
        true
    } catch (_: IOException) {
        discard(context, to)
        false
    } catch (_: SecurityException) {
        false
    }

    /** Takes away the empty file that Android has already made. */
    fun discard(context: Context, place: Uri) {
        runCatching { DocumentsContract.deleteDocument(context.contentResolver, place) }
    }
}
