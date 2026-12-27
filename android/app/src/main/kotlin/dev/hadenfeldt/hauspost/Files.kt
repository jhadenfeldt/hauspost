package dev.hadenfeldt.hauspost

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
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
