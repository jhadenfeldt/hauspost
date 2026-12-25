package io.github.jhadenfeldt.hauspost

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import uniffi.hauspost.Account
import uniffi.hauspost.FoundAccount
import uniffi.hauspost.InboxRow
import uniffi.hauspost.Mail
import uniffi.hauspost.MailException
import uniffi.hauspost.Message
import uniffi.hauspost.SignIn
import uniffi.hauspost.Undo
import uniffi.hauspost.findServer
import uniffi.hauspost.signIn

data class UiState(
    /** False until storage has been read once, to avoid a flash of the wrong screen. */
    val ready: Boolean = false,
    val accounts: List<Account> = emptyList(),
    /** The chosen tab. Null is All. */
    val tab: Long? = null,
    val counts: Map<Long?, Int> = emptyMap(),
    val new: List<InboxRow> = emptyList(),
    val seen: List<InboxRow> = emptyList(),
    val refreshing: Boolean = false,
    val problems: Map<Long, MailException> = emptyMap(),
    val open: OpenConversation? = null,
    val adding: AddAccount? = null,
    val toast: Toast? = null,
)

data class OpenConversation(
    val account: Long,
    val thread: String,
    val subject: String,
    val messages: List<Message> = emptyList(),
    val loading: Boolean = true,
)

data class Toast(val archived: Boolean, val undo: Undo)

data class AddAccount(
    val step: Int = 1,
    val address: String = "",
    /** Null until the user chooses to type it. */
    val server: String? = null,
    val foundServer: String = "",
    val username: String = "",
    val password: String = "",
    val signIn: SignIn? = null,
    val found: List<FoundAccount> = emptyList(),
    val name: String = "",
    val color: Int = 0,
    val inAll: Boolean = true,
    /** Remote ids of the shared mailboxes to add. */
    val shared: Set<String> = emptySet(),
    val busy: Boolean = false,
    val error: MailException? = null,
)

class MailViewModel(app: Application, private val io: CoroutineDispatcher, openMail: () -> Mail) : AndroidViewModel(app) {
    @Suppress("unused") // used by the system
    constructor(app: Application) : this(app, Dispatchers.IO, { (app as App).mail })

    private val mail by lazy(openMail)
    private val _state = MutableStateFlow(UiState())
    val state: StateFlow<UiState> = _state
    private val reading = Mutex()
    private val syncs = mutableMapOf<Long, Job>()
    private var seenLimit = PAGE

    init {
        viewModelScope.launch { reload() }
    }

    /** Reads the screen's content from storage. */
    private suspend fun reload() = reading.withLock {
        val tab = _state.value.tab
        val limit = seenLimit
        val open = _state.value.open
        val read = withContext(io) {
            val accounts = mail.accounts()
            val shown = tab.takeIf { id -> accounts.any { it.id == id } }
            _state.value.copy(
                accounts = accounts,
                tab = shown,
                counts = (accounts.map { it.id } + null).associateWith { mail.newCount(it).toInt() },
                new = mail.inbox(shown, false, 0u, 1000u),
                seen = mail.inbox(shown, true, 0u, limit.toUInt()),
            ) to open?.let { mail.conversation(it.account, it.thread) }
        }
        val (inbox, messages) = read
        _state.update { now ->
            // The user may have moved on while this was reading.
            val current = now.open?.takeIf { it.account == open?.account && it.thread == open.thread }
            now.copy(
                ready = true,
                accounts = inbox.accounts,
                counts = inbox.counts,
                tab = if (now.tab == tab) inbox.tab else now.tab,
                new = if (now.tab == tab) inbox.new else now.new,
                seen = if (now.tab == tab) inbox.seen else now.seen,
                open = if (current != null && messages != null) current.copy(messages = messages) else now.open,
            )
        }
    }

    // ---- Syncing ----

    fun syncAll() {
        viewModelScope.launch {
            withContext(io) { mail.accounts() }.forEach { sync(it.id) }
        }
    }

    fun refresh() {
        viewModelScope.launch {
            _state.update { it.copy(refreshing = true) }
            withContext(io) { mail.accounts() }.map { sync(it.id) }.joinAll()
            _state.update { it.copy(refreshing = false) }
        }
    }

    private fun sync(account: Long): Job {
        syncs[account]?.takeIf { it.isActive }?.let { return it }
        return viewModelScope.launch {
            val problem = try {
                do {
                    val more = withContext(io) { mail.sync(account) }
                    reload()
                } while (more)
                null
            } catch (e: MailException) {
                e
            }
            _state.update { it.copy(problems = if (problem == null) it.problems - account else it.problems + (account to problem)) }
        }.also { syncs[account] = it }
    }

    /** Changes storage at once, then tells the server. */
    private fun act(account: Long?, change: () -> Unit) {
        viewModelScope.launch {
            try {
                withContext(io) { change() }
            } catch (e: MailException) {
                if (account != null) _state.update { it.copy(problems = it.problems + (account to e)) }
                return@launch
            }
            reload()
            if (account == null) {
                syncAll()
            } else {
                syncs[account]?.join() // a sync that started earlier would miss this action
                sync(account)
            }
        }
    }

    // ---- Inbox ----

    fun showTab(account: Long?) {
        seenLimit = PAGE
        _state.update { it.copy(tab = account) }
        viewModelScope.launch { reload() }
    }

    fun loadMoreSeen() {
        if (_state.value.seen.size < seenLimit) return
        seenLimit += PAGE
        viewModelScope.launch { reload() }
    }

    fun markSeen(row: InboxRow) = act(row.account) { mail.markSeen(row.account, row.thread, true) }

    fun markAllSeen() {
        val tab = _state.value.tab
        act(tab) { mail.markAllSeen(tab) }
    }

    fun archive(account: Long, thread: String) = remove(account, archived = true) { mail.archive(account, thread) }

    fun delete(account: Long, thread: String) = remove(account, archived = false) { mail.delete(account, thread) }

    private fun remove(account: Long, archived: Boolean, change: () -> Undo) {
        _state.update { it.copy(open = null) }
        act(account) {
            val undo = change()
            _state.update { it.copy(toast = Toast(archived, undo)) }
        }
    }

    fun undo(toast: Toast) {
        dismiss(toast)
        act(null) { mail.undo(toast.undo) }
    }

    fun dismiss(toast: Toast) = _state.update { if (it.toast === toast) it.copy(toast = null) else it }

    // ---- Conversation ----

    fun open(row: InboxRow) {
        _state.update { it.copy(open = OpenConversation(row.account, row.thread, row.subject), toast = null) }
        act(row.account) { mail.markSeen(row.account, row.thread, true) }
        viewModelScope.launch {
            reload()
            try {
                withContext(io) { mail.loadConversation(row.account, row.thread) }
                reload()
            } catch (_: MailException) {
                // What is stored stays on screen. The sync reports the problem.
            }
            _state.update { now ->
                val open = now.open
                if (open?.thread == row.thread && open.account == row.account) now.copy(open = open.copy(loading = false)) else now
            }
        }
    }

    fun closeConversation() = _state.update { it.copy(open = null) }

    // ---- Accounts ----

    fun removeAccount(id: Long) = act(null) { mail.removeAccount(id) }

    fun startAdding() = _state.update { it.copy(adding = AddAccount(color = it.accounts.size % COLORS), toast = null) }

    fun stopAdding() = _state.update { it.copy(adding = null) }

    fun edit(change: (AddAccount) -> AddAccount) = _state.update { it.copy(adding = it.adding?.let(change)) }

    fun stepBack() = when (_state.value.adding?.step) {
        2 -> edit { it.copy(step = 1, password = "", error = null) }
        else -> stopAdding()
    }

    fun nextStep() {
        val form = _state.value.adding?.takeUnless { it.busy } ?: return
        edit { it.copy(busy = true, error = null) }
        viewModelScope.launch {
            try {
                when (form.step) {
                    1 -> {
                        val server = withContext(io) { findServer(form.address.trim(), form.server) }
                        edit { it.copy(step = 2, foundServer = server, username = form.address.trim()) }
                    }
                    2 -> {
                        val login = withContext(io) { signIn(form.foundServer, form.username.trim(), form.password) }
                        val name = form.address.substringAfter('@').substringBefore('.').replaceFirstChar { it.uppercase() }
                        edit { it.copy(step = 3, password = "", signIn = login, found = login.accounts(), name = name) }
                    }
                    else -> {
                        withContext(io) { save(form) }
                        reload()
                        stopAdding()
                        syncAll()
                    }
                }
            } catch (e: MailException) {
                edit { it.copy(error = e, server = if (e is MailException.ServerNotFound) it.server.orEmpty() else it.server) }
            }
            edit { it.copy(busy = false) }
        }
    }

    private fun save(form: AddAccount) {
        val login = checkNotNull(form.signIn)
        val (own, shared) = form.found.partition { it.personal }
        for (account in own) {
            mail.addAccount(login, account.remoteId, form.name.trim().ifEmpty { account.name }, form.color.toUByte(), form.inAll)
        }
        shared.filter { it.remoteId in form.shared }.forEachIndexed { i, account ->
            val name = account.name.substringBefore('@').replaceFirstChar { it.uppercase() }
            mail.addAccount(login, account.remoteId, name, ((form.color + 1 + i) % COLORS).toUByte(), form.inAll)
        }
    }

    companion object {
        const val COLORS = 4
        private const val PAGE = 200
    }
}
