package dev.hadenfeldt.hauspost

import android.app.Application
import android.content.Context
import android.text.format.DateFormat
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import uniffi.hauspost.Account
import uniffi.hauspost.Draft
import uniffi.hauspost.FoundAccount
import uniffi.hauspost.InboxRow
import uniffi.hauspost.Mail
import uniffi.hauspost.MailException
import uniffi.hauspost.Message
import uniffi.hauspost.QuoteIntro
import uniffi.hauspost.Sender
import uniffi.hauspost.SignIn
import uniffi.hauspost.Undo
import uniffi.hauspost.findServer
import uniffi.hauspost.signIn
import java.util.Date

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
    /** Addresses to write from. Empty until the first sync, or when no account can send. */
    val senders: List<Sender> = emptyList(),
    val drafts: List<Draft> = emptyList(),
    val showDrafts: Boolean = false,
    /** What is in Junk, while that screen is open. */
    val spam: List<InboxRow>? = null,
    val adding: AddAccount? = null,
    val toast: Toast? = null,
)

data class OpenConversation(
    val account: Long,
    val thread: String,
    val subject: String,
    /** Opened from the Spam screen. */
    val spam: Boolean = false,
    val messages: List<Message> = emptyList(),
    val loading: Boolean = true,
)

sealed interface Toast {
    data class Moved(val how: Move, val undo: Undo) : Toast
    data class Sending(val draft: Long, val account: String) : Toast
    class AlreadySent : Toast
}

enum class Move { Archived, Deleted, Spam, NotSpam }

/** The message on the compose screen. */
data class Composing(
    val draft: Draft,
    /** Nothing has been written yet, so closing leaves nothing behind. */
    val untouched: Boolean,
    val saved: Boolean = false,
    /** People to choose from while typing in an address field. */
    val people: List<String> = emptyList(),
    val sending: Boolean = false,
    val error: MailException? = null,
)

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

class MailViewModel(
    app: Application,
    private val io: CoroutineDispatcher,
    private val sendInBackground: (delayMillis: Long) -> Unit = {},
    openMail: () -> Mail,
) : AndroidViewModel(app) {
    @Suppress("unused") // used by the system
    constructor(app: Application) : this(app, Dispatchers.IO, { SendWorker.schedule(app, it) }, { (app as App).mail })

    private val mail by lazy(openMail)
    private val _state = MutableStateFlow(UiState())
    val state: StateFlow<UiState> = _state
    private val reading = Mutex()
    private val syncs = mutableMapOf<Long, Job>()
    private var seenLimit = PAGE

    /** Compose state and not part of [state], because text fields need every change at once. */
    var composing by mutableStateOf<Composing?>(null)
        private set
    private val writing = Mutex()
    private var autosave: Job? = null
    private var lookup: Job? = null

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
                senders = mail.senders(),
                drafts = mail.drafts(),
                spam = if (_state.value.spam != null) mail.spam() else null,
            ) to open?.let { mail.conversation(it.account, it.thread, it.spam) }
        }
        val (inbox, messages) = read
        _state.update { now ->
            // The user may have moved on while this was reading.
            val current = now.open?.takeIf { it.account == open?.account && it.thread == open.thread }
            now.copy(
                ready = true,
                accounts = inbox.accounts,
                counts = inbox.counts,
                senders = inbox.senders,
                drafts = inbox.drafts,
                spam = if (now.spam != null) inbox.spam ?: now.spam else null,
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

    fun archive(account: Long, thread: String) = remove(account, Move.Archived) { mail.archive(account, thread) }

    fun delete(account: Long, thread: String) = remove(account, Move.Deleted) { mail.delete(account, thread) }

    fun markSpam(account: Long, thread: String) = remove(account, Move.Spam) { mail.markSpam(account, thread) }

    /** The conversation goes to the inbox. When it is there already, it stays open. */
    fun markNotSpam(account: Long, thread: String) =
        remove(account, Move.NotSpam, close = _state.value.open?.spam == true) { mail.markNotSpam(account, thread) }

    private fun remove(account: Long, how: Move, close: Boolean = true, change: () -> Undo) {
        if (close) _state.update { it.copy(open = null) }
        act(account) {
            val undo = change()
            _state.update { it.copy(toast = Toast.Moved(how, undo)) }
        }
    }

    fun undo(toast: Toast) {
        dismiss(toast)
        when (toast) {
            is Toast.Moved -> act(null) { mail.undo(toast.undo) }
            is Toast.Sending -> openDraft(toast.draft)
            is Toast.AlreadySent -> Unit
        }
    }

    fun dismiss(toast: Toast) = _state.update { if (it.toast === toast) it.copy(toast = null) else it }

    // ---- Spam ----

    fun showSpam() {
        _state.update { it.copy(spam = emptyList()) }
        viewModelScope.launch {
            reload()
            withContext(io) { mail.accounts() }.map { account ->
                launch {
                    try {
                        withContext(io) { mail.loadSpam(account.id) }
                    } catch (e: MailException) {
                        _state.update { it.copy(problems = it.problems + (account.id to e)) }
                    }
                }
            }.joinAll()
            reload()
        }
    }

    fun closeSpam() = _state.update { it.copy(spam = null) }

    // ---- Conversation ----

    fun open(row: InboxRow) {
        val spam = _state.value.spam != null
        _state.update { it.copy(open = OpenConversation(row.account, row.thread, row.subject, spam), toast = null) }
        if (!spam) act(row.account) { mail.markSeen(row.account, row.thread, true) }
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

    // ---- Writing ----

    fun showDrafts(show: Boolean) = _state.update { it.copy(showDrafts = show) }

    fun compose() {
        val tab = _state.value.tab
        startWriting { mail.newDraft(tab) }
    }

    fun reply(all: Boolean) {
        val open = _state.value.open ?: return
        startWriting { mail.reply(open.account, open.thread, all, Intro(getApplication())) }
    }

    /** Opens a draft, or stops a message that is waiting to be sent. */
    fun openDraft(id: Long) = startWriting { mail.takeBack(id) }

    private fun startWriting(find: () -> Draft?) {
        if (composing != null) return
        viewModelScope.launch {
            val draft = try {
                writing.withLock { // a draft closed a moment ago is saved first
                    withContext(io) {
                        val known = mail.drafts().map { it.id }
                        find()?.let { Composing(it, untouched = it.id !in known) }
                    }
                }
            } catch (e: MailException) {
                _state.value.accounts.firstOrNull()?.let { a -> _state.update { it.copy(problems = it.problems + (a.id to e)) } }
                return@launch
            }
            if (draft == null) _state.update { it.copy(toast = Toast.AlreadySent()) }
            composing = draft
            reload()
        }
    }

    fun write(change: (Draft) -> Draft) {
        val now = composing?.takeUnless { it.sending } ?: return
        composing = now.copy(draft = change(now.draft), untouched = false, saved = false, error = null)
        autosave?.cancel()
        autosave = viewModelScope.launch {
            delay(600)
            store()
        }
    }

    /** Looks for people whose name or address starts with what is being typed. */
    fun lookUp(typed: String) {
        lookup?.cancel()
        lookup = viewModelScope.launch {
            val found = if (typed.isBlank()) emptyList() else withContext(io) { mail.people(typed) }
            composing = composing?.copy(people = found)
        }
    }

    fun saveDraftNow() {
        autosave?.cancel()
        viewModelScope.launch { store() }
    }

    /** One at a time, and always the latest text. */
    private suspend fun store() = writing.withLock {
        val now = composing?.takeUnless { it.saved || it.untouched } ?: return@withLock
        withContext(io) { mail.saveDraft(now.draft) }
        composing = composing?.let { if (it.draft == now.draft) it.copy(saved = true) else it }
    }

    fun closeDraft() {
        val now = composing?.takeUnless { it.sending } ?: return
        if (now.untouched) return discardDraft()
        autosave?.cancel()
        composing = null
        viewModelScope.launch {
            writing.withLock { withContext(io) { mail.saveDraft(now.draft) } }
            reload()
        }
    }

    fun discardDraft() {
        val now = composing?.takeUnless { it.sending } ?: return
        autosave?.cancel()
        composing = null
        viewModelScope.launch {
            writing.withLock { withContext(io) { mail.discardDraft(now.draft.id) } }
            reload()
        }
    }

    fun send() {
        val now = composing?.takeUnless { it.sending } ?: return
        autosave?.cancel()
        composing = now.copy(sending = true, error = null)
        viewModelScope.launch {
            try {
                writing.withLock { withContext(io) { mail.sendLater(now.draft, SEND_DELAY.toULong()) } }
            } catch (e: MailException) {
                composing = now.copy(untouched = false, error = e)
                return@launch
            }
            sendInBackground(SEND_DELAY)
            composing = null
            val account = _state.value.accounts.firstOrNull { it.id == now.draft.account }?.name.orEmpty()
            _state.update { it.copy(open = null, toast = Toast.Sending(now.draft.id, account)) }
            reload()
            delay(SEND_DELAY + 50)
            syncs[now.draft.account]?.join() // a sync that started earlier would miss the message
            sync(now.draft.account)
        }
    }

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

        /** Time to press Undo. A little longer than the button is there. */
        const val SEND_DELAY = 7_000L
    }
}

private class Intro(private val context: Context) : QuoteIntro {
    override fun line(name: String, at: Long): String {
        val date = Date(at * 1000)
        val day = DateFormat.getLongDateFormat(context).format(date)
        return context.getString(R.string.quote_intro, day, DateFormat.getTimeFormat(context).format(date), name)
    }
}
