package dev.hadenfeldt.hauspost

import android.content.Context
import androidx.core.content.edit
import uniffi.hauspost.OwnFolder

/** What is unfolded in the menu: accounts and folders with others in them. All are folded until the user opens them. */
object OpenFolders {
    private fun settings(context: Context) = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    fun read(context: Context): Set<String> = settings(context).getStringSet("open_folders", null).orEmpty().toSet()

    fun save(context: Context, open: Set<String>) = settings(context).edit { putStringSet("open_folders", open) }

    fun key(account: Long) = "$account"

    fun key(folder: OwnFolder) = "${folder.account}/${folder.mailbox}"

    /** The folders of one account that are to be seen, and whether each has others in it. */
    fun visible(folders: List<OwnFolder>, open: Set<String>): List<Pair<OwnFolder, Boolean>> {
        var foldedAt: UInt? = null
        return folders.mapIndexedNotNull { i, folder ->
            if (foldedAt?.let { folder.depth > it } == true) return@mapIndexedNotNull null
            val hasMore = folders.getOrNull(i + 1)?.let { it.depth > folder.depth } == true
            foldedAt = folder.depth.takeIf { hasMore && key(folder) !in open }
            folder to hasMore
        }
    }
}
