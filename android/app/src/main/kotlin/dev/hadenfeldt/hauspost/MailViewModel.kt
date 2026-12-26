package dev.hadenfeldt.hauspost

import android.app.Application
import android.content.Context
import android.net.Uri
import android.text.format.DateFormat
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.net.toUri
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
import uniffi.hauspost.Category
import uniffi.hauspost.Draft
import uniffi.hauspost.FoundAccount
import uniffi.hauspost.InboxRow
import uniffi.hauspost.Mail
import uniffi.hauspost.MailException
import uniffi.hauspost.Message
import uniffi.hauspost.QuoteIntro
import uniffi.hauspost.Sender
import uniffi.hauspost.SignIn
import uniffi.hauspost.Sorting
import uniffi.hauspost.Undo
import uniffi.hauspost.findImported
import uniffi.hauspost.findServer
import uniffi.hauspost.signIn
import java.io.IOException
import java.util.Date

data class UiState(
    /** False until storage has been read once, to avoid a flash of the wrong screen. */
    val ready: Boolean = false,
    val accounts: List<Account> = emptyList(),
    /** The chosen tab. Null is All. */
    val tab: Long? = null,
    /** How much is new in Primary, for each tab. */
    val counts: Map<Long?, Int> = emptyMap(),
    /** What is new in Primary. */
    val new: List<InboxRow> = emptyList(),
    /** How much is new in the other groups of the chosen tab. Those without new mail are not in it. */
    val groups: Map<Category, Int> = emptyMap(),
    /** The group whose list is open, and what is new in it. */
    val group: Category? = null,
    val grouped: List<InboxRow> = emptyList(),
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
    /** What is chosen on the Notifications screen, while that is open. */
    val delivery: Delivery? = null,
    val onlyPrimary: Boolean = true,
    /** The groups that are kept apart from Primary. */
    val categories: List<Category> = listOf(Category.UPDATES, Category.PROMOTIONS),
    val swipes: Swipes = Swipes(),
    val showSettings: Boolean = false,
    /** The text on the page of the log, while that is open. */
    val log: String? = null,
    /** The account whose page is open. */
    val editing: Long? = null,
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
    /** Null when there is nothing to choose, as for spam. */
    val sorting: Sorting? = null,
)

sealed interface Toast {
    data class Moved(val how: Move, val undo: Undo, val conversations: Int = 1) : Toast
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
    /** From 1 to 3, or 0 while choosing accounts from a settings file. */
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
    /** While importing: the accounts to choose from, and then the chosen ones. */
    val imported: List<Imported> = emptyList(),
    /** Which of [imported] this form is for. */
    val position: Int = 0,
    /** A message about the settings file. */
    val fileError: Int? = null,
) {
    val importing get() = imported.isNotEmpty()

    /** Google only accepts app passwords, so it gets its own screen. */
    val isGmail get() = foundServer.startsWith("imaps://imap.gmail.com/")
}

class MailViewModel(
    app: Application,
    private val io: CoroutineDispatcher,
    private val sendInBackground: (delayMillis: Long) -> Unit = {},
    /** Called when there are other accounts to watch, or another way to do it. */
    private val arrangeDelivery: () -> Unit = {},
    openMail: () -> Mail,
) : AndroidViewModel(app) {
    @Suppress("unused") // used by the system
    constructor(app: Application) : this(
        app, Dispatchers.IO, { SendWorker.schedule(app, it) },
        {
            Delivery.arrange(app)
            if (Delivery.of(app) == Delivery.Instant) PushService.start(app, refresh = true)
            (app as App).scope.launch { app.notifier.update() } // each account has its own settings in Android
        },
        { (app as App).mail },
    )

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
        _state.update { it.copy(swipes = Swipes.of(app)) }
        viewModelScope.launch { reload() }
    }

    /** Reads the screen's content from storage. */
    private suspend fun reload() = reading.withLock {
        val tab = _state.value.tab
        val limit = seenLimit
        val open = _state.value.open
        val group = _state.value.group
        val read = withContext(io) {
            val accounts = mail.accounts()
            val shown = tab.takeIf { id -> accounts.any { it.id == id } }
            _state.value.copy(
                accounts = accounts,
                categories = mail.categories(),
                tab = shown,
                counts = (accounts.map { it.id } + null).associateWith { mail.newCount(it).toInt() },
                new = mail.inbox(shown, false, 0u, 1000u),
                groups = listOf(Category.UPDATES, Category.PROMOTIONS).associateWith { mail.newCountIn(shown, it).toInt() }.filterValues { it > 0 },
                grouped = group?.let { mail.newIn(shown, it) }.orEmpty(),
                seen = mail.inbox(shown, true, 0u, limit.toUInt()),
                senders = mail.senders(),
                drafts = mail.drafts(),
                spam = if (_state.value.spam != null) mail.spam() else null,
            ) to open?.let {
                it.copy(
                    messages = mail.conversation(it.account, it.thread, it.spam),
                    sorting = if (it.spam) null else mail.sorting(it.account, it.thread),
                )
            }
        }
        val (inbox, conversation) = read
        _state.update { now ->
            // The user may have moved on while this was reading.
            val current = now.open?.takeIf { it.account == open?.account && it.thread == open.thread }
            now.copy(
                ready = true,
                accounts = inbox.accounts,
                categories = inbox.categories,
                counts = inbox.counts,
                senders = inbox.senders,
                drafts = inbox.drafts,
                spam = if (now.spam != null) inbox.spam ?: now.spam else null,
                tab = if (now.tab == tab) inbox.tab else now.tab,
                new = if (now.tab == tab) inbox.new else now.new,
                groups = if (now.tab == tab) inbox.groups else now.groups,
                grouped = if (now.tab == tab && now.group == group) inbox.grouped else now.grouped,
                seen = if (now.tab == tab) inbox.seen else now.seen,
                open = if (current != null && conversation != null) current.copy(messages = conversation.messages, sorting = conversation.sorting) else now.open,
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

    fun markSeen(row: InboxRow, seen: Boolean = true) = act(row.account) { mail.markSeen(row.account, row.thread, seen) }

    fun swipe(row: InboxRow, swipe: Swipe, seen: Boolean) = when (swipe) {
        Swipe.Archive -> archive(row.account, row.thread)
        Swipe.Delete -> delete(row.account, row.thread)
        Swipe.Read -> markSeen(row, !seen)
        Swipe.Spam -> markSpam(row.account, row.thread)
        Swipe.None -> Unit
    }

    fun markAllSeen() {
        val tab = _state.value.tab
        act(tab) { mail.markAllSeen(tab) }
    }

    fun showGroup(group: Category?) {
        _state.update { it.copy(group = group, grouped = emptyList()) }
        if (group != null) viewModelScope.launch { reload() }
    }

    /** Only what is on screen, and not what arrived a moment ago. */
    fun markGroupSeen() {
        val rows = _state.value.grouped
        showGroup(null)
        act(null) { rows.forEach { mail.markSeen(it.account, it.thread, true) } }
    }

    fun archiveGroup() {
        val rows = _state.value.grouped
        showGroup(null)
        act(null) {
            val undo = mail.archiveAll(rows)
            _state.update { it.copy(toast = Toast.Moved(Move.Archived, undo, rows.size)) }
        }
    }

    /** Always puts mail from the sender of the open conversation in one group, or no longer. */
    fun sortSender(category: Category?) {
        val sender = _state.value.open?.sorting?.sender ?: return
        viewModelScope.launch {
            withContext(io) { mail.sortSender(sender, category) }
            reload()
        }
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

    // ---- Settings ----

    fun showSettings(show: Boolean) = _state.update { it.copy(showSettings = show) }

    fun choose(swipes: Swipes) {
        swipes.save(getApplication())
        _state.update { it.copy(swipes = swipes) }
    }

    fun showCategory(category: Category, on: Boolean) {
        viewModelScope.launch {
            withContext(io) { mail.showCategory(category, on) }
            reload()
        }
    }

    fun showLog(show: Boolean) {
        _state.update { it.copy(log = if (show) "" else null) }
        if (show) viewModelScope.launch {
            val text = withContext(io) { Log.read() }
            _state.update { if (it.log != null) it.copy(log = text) else it }
        }
    }

    fun clearLog() {
        viewModelScope.launch {
            withContext(io) { Log.clear() }
            showLog(true)
        }
    }

    fun shareLog() {
        val text = _state.value.log ?: return
        viewModelScope.launch { withContext(io) { Log.share(getApplication(), text) } }
    }

    fun editAccount(id: Long?) = _state.update { it.copy(editing = id) }

    fun saveAccount(account: Account) {
        editAccount(null)
        viewModelScope.launch {
            withContext(io) { 
                mail.updateAccount(account.id, account.name, account.color, account.inUnified)
                mail.setSorting(account.id, account.sorting)
            }
            reload()
            arrangeDelivery() // Android shows the name too
        }
    }

    // ---- Notifications ----

    /** Mail was fetched in the background. */
    fun showChanges() {
        viewModelScope.launch { reload() }
    }

    fun showNotifications(show: Boolean) = _state.update {
        it.copy(delivery = if (show) Delivery.of(getApplication()) else null, onlyPrimary = Delivery.onlyPrimary(getApplication()))
    }

    fun notifyOnlyPrimary(on: Boolean) {
        Delivery.setOnlyPrimary(getApplication(), on)
        _state.update { it.copy(onlyPrimary = on) }
    }

    fun choose(delivery: Delivery) {
        Delivery.choose(getApplication(), delivery)
        _state.update { it.copy(delivery = delivery) }
        arrangeDelivery()
    }

    fun openFromNotification(account: Long, thread: String) {
        closeDraft() // keeps it
        viewModelScope.launch {
            // It may have been deleted since, or its account removed.
            val newest = withContext(io) {
                if (mail.accounts().any { it.id == account }) mail.conversation(account, thread, false).lastOrNull() else null
            } ?: return@launch
            stopAdding()
            _state.update { it.copy(spam = null, group = null, showDrafts = false, delivery = null, showSettings = false, log = null, editing = null) }
            open(account, thread, newest.subject)
        }
    }

    // ---- Conversation ----

    fun open(row: InboxRow) = open(row.account, row.thread, row.subject)

    private fun open(account: Long, thread: String, subject: String) {
        val spam = _state.value.spam != null
        _state.update { it.copy(open = OpenConversation(account, thread, subject, spam), toast = null) }
        if (!spam) act(account) { mail.markSeen(account, thread, true) }
        viewModelScope.launch {
            reload()
            try {
                withContext(io) { mail.loadConversation(account, thread) }
                reload()
            } catch (_: MailException) {
                // What is stored stays on screen. The sync reports the problem.
            }
            _state.update { now ->
                val open = now.open
                if (open?.thread == thread && open.account == account) now.copy(open = open.copy(loading = false)) else now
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

    fun removeAccount(id: Long) {
        editAccount(null)
        act(null) {
            mail.removeAccount(id)
            arrangeDelivery()
        }
    }

    private fun usedColors() = _state.value.accounts.map { it.color.toInt() }

    fun startAdding() = _state.update { it.copy(adding = AddAccount(color = AccountColor.free(null, usedColors())), toast = null) }

    fun stopAdding() {
        stopWaiting()
        _state.update { it.copy(adding = null) }
    }

    /** What the server answers after this does not change the form. An account being saved still is. */
    private fun stopWaiting() {
        if (_state.value.adding?.step != 3) signingIn?.cancel()
    }

    private var signingIn: Job? = null

    fun edit(change: (AddAccount) -> AddAccount) = _state.update { it.copy(adding = it.adding?.let(change)) }

    fun stepBack() {
        stopWaiting()
        when (_state.value.adding?.step) {
            0 -> startAdding()
            2 -> edit { it.copy(step = 1, password = "", error = null, busy = false) }
            else -> stopAdding()
        }
    }

    /** Reads a settings file of K-9 Mail or Thunderbird. */
    fun importFrom(file: Uri) {
        stopWaiting()
        edit { it.copy(busy = true, error = null, fileError = null) }
        signingIn = viewModelScope.launch {
            val found = withContext(io) {
                try {
                    getApplication<Application>().contentResolver.openInputStream(file)?.use(::readSettingsFile)
                } catch (_: IOException) {
                    null
                } catch (_: SecurityException) {
                    null
                }
            }
            val own = _state.value.accounts.filter { it.personal }.map { it.username.lowercase() }
            val accounts = found.orEmpty().map { account ->
                val known = account.username.lowercase() in own || account.address.lowercase() in own
                account.copy(known = known, selected = !known)
            }
            edit {
                when {
                    found == null -> it.copy(busy = false, fileError = R.string.error_import_file)
                    accounts.isEmpty() -> it.copy(busy = false, fileError = R.string.error_import_empty)
                    else -> AddAccount(step = 0, imported = accounts)
                }
            }
        }
    }

    /** Leaves out one account from the settings file. */
    fun skip() {
        val form = _state.value.adding?.takeUnless { it.step == 3 && it.busy } ?: return
        signingIn?.cancel()
        startImport(form.imported, form.position + 1)
    }

    private fun startImport(accounts: List<Imported>, position: Int) {
        val account = accounts.getOrNull(position) ?: return stopAdding()
        edit {
            AddAccount(
                address = account.address, server = account.host, username = account.username,
                // Many people leave the address as the name, which is too long for a tab.
                name = account.name.takeUnless { '@' in it }.orEmpty(),
                color = AccountColor.free(account.color, usedColors()),
                imported = accounts, position = position,
            )
        }
        nextStep()
    }

    fun nextStep() {
        val form = _state.value.adding?.takeUnless { it.busy } ?: return
        if (form.step == 0) return startImport(form.imported.filter { it.selected }, 0)
        edit { it.copy(busy = true, error = null, fileError = null) }
        signingIn = viewModelScope.launch {
            try {
                when (form.step) {
                    1 -> {
                        val server = withContext(io) { if (form.importing) findFor(form) else findServer(form.address.trim(), form.server) }
                        // Some providers use another name than the address, and say so.
                        val username = server.toUri().getQueryParameter("login")
                        edit { it.copy(step = 2, foundServer = server, username = username ?: if (form.importing) form.username else form.address.trim()) }
                    }
                    2 -> {
                        val login = withContext(io) { signIn(form.address.trim(), form.foundServer, form.username.trim(), form.password) }
                        val name = form.address.substringAfter('@').substringBefore('.').replaceFirstChar { it.uppercase() }
                        edit { it.copy(step = 3, password = "", signIn = login, found = login.accounts(), name = form.name.ifEmpty { name }) }
                    }
                    else -> {
                        withContext(io) { save(form) }
                        reload()
                        syncAll()
                        arrangeDelivery()
                        // Null when the screen was closed in the meantime.
                        if (_state.value.adding != null) startImport(form.imported, form.position + 1)
                        return@launch
                    }
                }
            } catch (e: MailException) {
                Log.write("adding an account, step ${form.step}: ${e.javaClass.simpleName}")
                edit { it.copy(error = e, server = if (e is MailException.ServerNotFound) it.server.orEmpty() else it.server) }
            }
            edit { it.copy(busy = false) }
        }
    }

    /** The settings in the file may be out of date, so the domain of the address gets a chance too. */
    private fun findFor(form: AddAccount): String {
        val address = form.address.trim()
        val old = form.imported[form.position]
        try {
            // Not when the user has typed another server.
            if (old.incoming != null && form.server == old.host) return findImported(address, old.incoming, old.outgoing)
            if (!form.server.isNullOrBlank()) return findServer(address, form.server)
        } catch (_: MailException) {
        }
        return findServer(address, null)
    }

    private fun save(form: AddAccount) {
        val login = checkNotNull(form.signIn)
        val (own, shared) = form.found.partition { it.personal }
        for (account in own) {
            mail.addAccount(login, account.remoteId, form.name.trim().ifEmpty { account.name }, form.color.toUByte(), form.inAll)
        }
        val used = (usedColors() + form.color).toMutableList()
        for (account in shared.filter { it.remoteId in form.shared }) {
            val color = AccountColor.free(null, used).also { used += it }
            val name = account.name.substringBefore('@').replaceFirstChar { it.uppercase() }
            mail.addAccount(login, account.remoteId, name, color.toUByte(), form.inAll)
        }
    }

    companion object {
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
