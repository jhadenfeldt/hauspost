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
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import uniffi.hauspost.Account
import uniffi.hauspost.Answer
import uniffi.hauspost.Attachment
import uniffi.hauspost.Category
import uniffi.hauspost.Draft
import uniffi.hauspost.Folder
import uniffi.hauspost.Found
import uniffi.hauspost.FoundAccount
import uniffi.hauspost.InboxRow
import uniffi.hauspost.Mail
import uniffi.hauspost.MailException
import uniffi.hauspost.formatAddress
import uniffi.hauspost.Message
import uniffi.hauspost.OwnFolder
import uniffi.hauspost.Priority
import uniffi.hauspost.QuoteIntro
import uniffi.hauspost.Sender
import uniffi.hauspost.SignIn
import uniffi.hauspost.Snoozed
import uniffi.hauspost.Sorting
import uniffi.hauspost.Undo
import uniffi.hauspost.findServer
import uniffi.hauspost.finishInBrowser
import uniffi.hauspost.mostSent
import uniffi.hauspost.signIn
import java.io.File
import java.util.Date

data class UiState(
    /** False until storage has been read once, to avoid a flash of the wrong screen. */
    val ready: Boolean = false,
    val accounts: List<Account> = emptyList(),
    /** The accounts whose mail is shown. None means the unified inbox. */
    val tabs: Set<Long> = emptySet(),
    /** How much is new in Primary, for each account, and under null in the unified inbox. With Priority, only what matters. */
    val counts: Map<Long?, Int> = emptyMap(),
    /** What is new in Primary, or only what matters in it when there are two halves. */
    val new: List<InboxRow> = emptyList(),
    /** The other half. */
    val rest: List<InboxRow> = emptyList(),
    /** How much is new in Priority and in Other. Null when the mail shown is not sorted that way. */
    val halves: Halves? = null,
    /** Which of the two is on screen. */
    val other: Boolean = false,
    val priority: PriorityState = PriorityState(),
    val peek: Peek? = null,
    /** How much is new in the other groups of the chosen tab. Those without new mail are not in it. */
    val groups: Map<Category, Int> = emptyMap(),
    /** The newest few who wrote there. */
    val groupSenders: Map<Category, List<String>> = emptyMap(),
    /** When mail was last fetched without a problem, in seconds since 1970. */
    val checked: Long? = null,
    /** The group whose list is open, and what is new in it. */
    val group: Category? = null,
    val grouped: List<InboxRow> = emptyList(),
    /** The group is still being read, so an empty list says nothing yet. */
    val loadingList: Boolean = false,
    /** What has been read, or only what matters in it when there are two halves. */
    val seen: List<InboxRow> = emptyList(),
    val seenRest: List<InboxRow> = emptyList(),
    val refreshing: Boolean = false,
    val problems: Map<Long, MailException> = emptyMap(),
    val open: OpenConversation? = null,
    /** Addresses to write from. Empty until the first sync, or when no account can send. */
    val senders: List<Sender> = emptyList(),
    val drafts: List<Draft> = emptyList(),
    val showDrafts: Boolean = false,
    /** Mail that is not in the inbox for now. */
    val snoozed: List<Snoozed> = emptyList(),
    val showSnoozed: Boolean = false,
    /** The accounts shown in the drafts, the snoozed mail or a folder, or none for all. Apart from [tabs], so that the inbox hides nothing here. */
    val listTabs: Set<Long> = emptySet(),
    /** The conversation for which the user is choosing a time. */
    val snoozing: Snoozing? = null,
    /** What was searched for, while that screen is open. */
    val search: Search? = null,
    /** The folder whose list is open. */
    val folder: OpenFolder? = null,
    /** Those the user made. */
    val folders: List<OwnFolder> = emptyList(),
    /** What is chosen on the Notifications screen, while that is open. */
    val delivery: Delivery? = null,
    val onlyPrimary: Boolean = true,
    val onlyPriority: Boolean = false,
    /** The groups that are kept apart from Primary. */
    val categories: List<Category> = listOf(Category.UPDATES, Category.PROMOTIONS),
    val swipes: Swipes = Swipes(),
    /** Null when the user does not use them here. */
    val contacts: Contacts? = null,
    /** Whether to offer them while writing. */
    val offerContacts: Boolean = false,
    val showSettings: Boolean = false,
    val showInboxSettings: Boolean = false,
    val look: Look = Look(),
    val showAppearance: Boolean = false,
    /** The text on the page of the log, while that is open. */
    val log: String? = null,
    /** Whether the app measures how long things take. */
    val measuring: Boolean = false,
    /** The account whose page is open. */
    val editing: Long? = null,
    val adding: AddAccount? = null,
    val toast: Toast? = null,
) {
    /** What is new on the page on screen. */
    val page get() = if (halves != null && other) rest else new
    val pageSeen get() = if (halves != null && other) seenRest else seen
}

/** How many conversations of each account the engine finds at most. A server returns half as many messages. */
private const val MOST_FOUND = 200

/** How many new conversations the inbox lists. */
const val MOST_NEW = 1000

data class Search(
    val words: String = "",
    /** Only mail with an attachment. */
    val attached: Boolean = false,
    /** The account whose mail is shown, or null for all. */
    val account: Long? = null,
    /** Of every account. */
    val rows: List<Found> = emptyList(),
    /** What the servers found, by account. */
    val onServer: Map<Long, List<String>> = emptyMap(),
    /** The servers are still looking. */
    val busy: Boolean = false,
    /** Accounts whose server could not be asked. */
    val failed: Set<Long> = emptySet(),
    /** Senders to choose from while one is typed after `from:`. */
    val people: List<String> = emptyList(),
) {
    val asked get() = withoutEmptySender(words).isNotBlank() || attached
    val shown get() = rows.filter { account == null || it.row.account == account }
    /** There may be older mail that is not shown. */
    val more get() = rows.groupingBy { it.row.account }.eachCount().any { (id, count) -> (account == null || id == account) && count >= MOST_FOUND } ||
        onServer.any { (id, found) -> (account == null || id == account) && found.size >= MOST_FOUND / 2 }
}

/** [until] is what was chosen before, in milliseconds since 1970, if it is snoozed already. */
data class Snoozing(val account: Long, val thread: String, val until: Long?)

data class OpenFolder(
    val folder: Folder,
    val rows: List<Found> = emptyList(),
    val loading: Boolean = true,
    /** There is older mail to load. */
    val more: Boolean = false,
    /** Not every account could be asked. */
    val failed: Boolean = false,
)

/** How many conversations of a folder are read at first, and how many more each time. */
private const val FOLDER_PAGE = 200

data class Halves(val priority: Int, val other: Int)

data class OpenConversation(
    val account: Long,
    val thread: String,
    val subject: String,
    /** The folder it was opened from. What is done to it then only goes for what is in there. */
    val from: Folder? = null,
    val messages: List<Message> = emptyList(),
    val loading: Boolean = true,
    /** Null when there is nothing to choose, as for spam. */
    val sorting: Sorting? = null,
    /** Whether it is in Priority or in Other. Null when it is not sorted that way. */
    val priority: Boolean? = null,
    /** Mail that is elsewhere cannot be archived. */
    val inInbox: Boolean = true,
    /** In milliseconds since 1970. */
    val snoozedUntil: Long? = null,
    /** By message. */
    val unsubscribing: Map<String, Unsubscribing> = emptyMap(),
    /** Files being downloaded, and those where that failed. */
    val files: Map<FileKey, FileState> = emptyMap(),
    /** Downloaded, and to be opened as soon as the app is on screen. */
    val fileToOpen: FileToOpen? = null,
    /** The invitation being answered, by message, or the one where that failed. */
    val answering: Map<String, AnswerState> = emptyMap(),
) {
    val spam get() = from == Folder.Spam
    /** Only shows what is in Spam or Trash, which is not to be answered or sorted. */
    val setAside get() = spam || from == Folder.Trash
}

/** The message, and the place in its list of files. */
data class FileKey(val message: String, val index: Int)

enum class FileState { Loading, Failed }

enum class AnswerState { Sending, Failed }

data class FileToOpen(val file: File, val kind: String)

sealed interface Toast {
    /** [to] is the name of the folder, for [Move.Filed]. */
    data class Moved(val how: Move, val undo: Undo, val conversations: Int = 1, val to: String = "") : Toast
    data class Read(val undo: Undo) : Toast
    data class Sending(val draft: Long, val account: String) : Toast
    /** It goes out [at] a time, in milliseconds since 1970. */
    data class Scheduled(val draft: Long, val at: Long) : Toast
    /** [before] is the time chosen earlier, if it was snoozed already. */
    data class Snoozed(val account: Long, val thread: String, val until: Long, val before: Long?) : Toast
    /** [before] is what the user had chosen earlier, if anything. */
    data class Sorted(val account: Long, val thread: String, val priority: Boolean, val before: Boolean?) : Toast
    class AlreadySent : Toast
    /** Only says something, a text from the resources. */
    class Note(val text: Int) : Toast
}

enum class Move { Archived, Deleted, Spam, NotSpam, Filed }

/** The model that tells what matters. */
data class PriorityState(
    /** In bytes. */
    val size: Long = 0,
    val downloaded: Long = 0,
    val downloading: Boolean = false,
    /** Has more to read, so some mail in Other may still move. */
    val sorting: Boolean = false,
    val error: MailException? = null,
) {
    val ready get() = size > 0 && downloaded == size
}

/** A preview of a conversation that leaves it unread. */
data class Peek(
    val row: InboxRow,
    val seen: Boolean,
    /** The newest one. */
    val message: Message? = null,
    val loading: Boolean = true,
    /** Null when the conversation is not sorted that way. */
    val priority: Boolean? = null,
    val inInbox: Boolean = true,
)

enum class Unsubscribing { Asking, Asked, Failed }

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
    /** Names of files that were not added. */
    val tooLarge: List<String> = emptyList(),
    val unreadable: List<String> = emptyList(),
)

data class AddAccount(
    /** From 1 to 3. */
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
    /** Whether Google can be asked in the browser. */
    val google: Boolean = false,
    /** The user would rather use an app password. */
    val appPassword: Boolean = false,
    /** For an account that is here already. */
    val again: Boolean = false,
    val busy: Boolean = false,
    val error: MailException? = null,
) {
    val inBrowser get() = google && !appPassword && provider == AppPassword.Google

    val provider get() = AppPassword.entries.firstOrNull { foundServer.startsWith("imaps://${it.host}/") }
}

/** Providers that only accept app passwords, so they get their own screen. */
enum class AppPassword(val host: String, val page: String, val title: Int, val text: Int, val create: Int, val open: Int, val paste: Int, val refused: Int) {
    Google(
        "imap.gmail.com", "https://myaccount.google.com/apppasswords",
        R.string.google_title, R.string.google_text, R.string.google_create_text, R.string.google_open, R.string.google_paste, R.string.error_auth_google,
    ),
    Yahoo(
        "imap.mail.yahoo.com", "https://login.yahoo.com/account/security",
        R.string.yahoo_title, R.string.yahoo_text, R.string.yahoo_create_text, R.string.yahoo_open, R.string.yahoo_paste, R.string.error_auth_yahoo,
    ),
}

class MailViewModel(
    app: Application,
    private val io: CoroutineDispatcher,
    private val sendInBackground: (delayMillis: Long) -> Unit = {},
    /** Called when there are other accounts to watch, or another way to do it. */
    private val arrangeDelivery: () -> Unit = {},
    /** Puts drafts on the server, even when the app is closed by then. */
    private val storeInBackground: (delayMillis: Long) -> Unit = {},
    /** Called when there is another time to wake up, or none. See [Waker]. */
    private val wakeAt: (Long?) -> Unit = {},
    private val googleClient: String = GoogleSignIn.client(app),
    private val openPriority: (Mail) -> Priority = { Priority(it, App.priorityFolder(app).path) },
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
        { SendWorker.schedule(app, it, draft = true) },
        { Waker.set(app, it) },
        openPriority = { (app as App).priority },
        openMail = { (app as App).mail },
    )

    private val mail by lazy(openMail)
    private val _state = MutableStateFlow(UiState())
    val state: StateFlow<UiState> = _state
    private val reading = Mutex()
    private val syncs = mutableMapOf<Long, Job>()
    private var seenLimit = PAGE
    private var nextDue: Long? = null

    /** Compose state and not part of [state], because text fields need every change at once. */
    var composing by mutableStateOf<Composing?>(null)
        private set
    private val writing = Mutex()
    private var autosave: Job? = null
    private var lookup: Job? = null
    private var peeking: Job? = null
    /** Drafts to which files are being added, and how many times. */
    var attaching by mutableStateOf(emptyMap<Long, Int>())
        private set

    /** Files still on their way to these are no longer needed. */
    private val discarded = mutableSetOf<Long>()

    /** A draft is on its way to the screen. */
    private var opening = false

    /** What is in the search field. Compose state for the same reason. */
    var searchText by mutableStateOf("")
        private set
    private var searching: Job? = null
    /** One search at a time for each account. While the user types, only the newest is left to wait. */
    private val searches = mutableMapOf<Long, Mutex>()
    private var signingIn: Job? = null

    private val priority by lazy { openPriority(mail) }
    private var sorting: Job? = null
    private var sortAgain = false
    private var unloading: Job? = null
    private var downloading: Job? = null

    // Everything above is in place before other threads use it, which can be at once. Nothing may be declared below.
    init {
        Log.arrange(app)
        Log.begin("open the app, until the inbox shows")
        _state.update { it.copy(swipes = Swipes.of(app), look = Look.of(app), measuring = Log.measuring) }
        viewModelScope.launch {
            lookForModel()
            reload()
            withContext(io) { Files.forgetOld(app) }
        }
    }

    /** Reads the screen's content from storage. */
    private suspend fun reload() {
        val asked = System.nanoTime()
        reading.withLock {
            Log.took("inbox: waited for the reading before", (System.nanoTime() - asked) / 1_000_000)
            Log.timed("inbox: read all") { readAll() }
        }
        sortByPriority()
    }

    private suspend fun readAll() {
        val tabs = _state.value.tabs
        val limit = seenLimit
        val open = _state.value.open
        val group = _state.value.group
        val folder = _state.value.folder
        val listTabs = _state.value.listTabs
        val ready = _state.value.priority.ready
        val read = withContext(io) {
            mail.wake()
            mail.nextDue().let { if (it != nextDue) wakeAt(it); nextDue = it }
            val accounts = Log.timed("inbox: accounts") { mail.accounts() }
            val shown = accounts.map { it.id }.filter { it in tabs }
            val sorted = ready && accounts.any { it.priority && if (shown.isEmpty()) it.inUnified else it.id in shown }
            val new = Log.timed("inbox: new mail") { mail.newMail(shown, sorted, group, MOST_NEW.toUInt()) }
            val counts = Log.timed("inbox: counts") { mail.newCounts(ready) }
            val unified = when {
                shown.isEmpty() -> new.count
                ready -> mail.newCountBy(emptyList(), true)
                else -> mail.newCount(emptyList())
            }
            _state.value.copy(
                accounts = accounts,
                categories = mail.categories(),
                tabs = shown.toSet(),
                counts = accounts.associate { it.id to (counts[it.id] ?: 0u).toInt() } + (null to unified.toInt()),
                new = new.rows,
                rest = new.other,
                halves = if (sorted) Halves(new.count.toInt(), new.otherCount.toInt()) else null,
                groups = mapOf(Category.UPDATES to new.updates.toInt(), Category.PROMOTIONS to new.promotions.toInt()).filterValues { it > 0 },
                groupSenders = mapOf(Category.UPDATES to new.updatesFrom, Category.PROMOTIONS to new.promotionsFrom),
                grouped = new.group,
                seen = Log.timed("inbox: seen") { if (sorted) mail.seenBy(shown, true, limit.toUInt()) else mail.inbox(shown, true, 0u, limit.toUInt()) },
                seenRest = if (sorted) Log.timed("inbox: seen in Other") { mail.seenBy(shown, false, limit.toUInt()) } else emptyList(),
                senders = mail.senders(),
                drafts = Log.timed("inbox: drafts") { mail.drafts() },
                snoozed = mail.snoozed(),
                folders = mail.folders(),
                folder = folder?.let { it.copy(rows = Log.timed("folder: on the phone") { mail.folder(it.folder, listTabs.toList(), reached.filterKeys(among(listTabs)::contains), folderLimit.toUInt()) }) },
                search = _state.value.search?.let { search ->
                    if (search.asked) search.copy(rows = Log.timed("search: on the phone") { mail.search(search.words, search.attached, search.onServer, names(search.words)) }) else search
                },
            ) to open?.let {
                it.copy(
                    messages = Log.timed("inbox: open mail") { mail.conversation(it.account, it.thread, it.from) },
                    sorting = if (it.setAside) null else mail.sorting(it.account, it.thread),
                    priority = if (it.setAside || !ready) null else mail.priority(it.account, it.thread),
                    inInbox = mail.inInbox(it.account, it.thread),
                    snoozedUntil = mail.snoozedUntil(it.account, it.thread),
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
                snoozed = inbox.snoozed,
                // What it looks for may have changed by now. Then that search shows its own.
                search = now.search?.let { if (it.words == inbox.search?.words && it.attached == inbox.search.attached && it.onServer == inbox.search.onServer) it.copy(rows = inbox.search.rows) else it },
                folders = inbox.folders,
                folder = now.folder?.let { if (it.folder == folder?.folder && now.listTabs == listTabs) it.copy(rows = inbox.folder?.rows ?: it.rows) else it },
                tabs = if (now.tabs == tabs) inbox.tabs else now.tabs,
                new = if (now.tabs == tabs) inbox.new else now.new,
                rest = if (now.tabs == tabs) inbox.rest else now.rest,
                halves = if (now.tabs == tabs) inbox.halves else now.halves,
                groups = if (now.tabs == tabs) inbox.groups else now.groups,
                groupSenders = if (now.tabs == tabs) inbox.groupSenders else now.groupSenders,
                grouped = if (now.tabs == tabs && now.group == group) inbox.grouped else now.grouped,
                seen = if (now.tabs == tabs) inbox.seen else now.seen,
                seenRest = if (now.tabs == tabs) inbox.seenRest else now.seenRest,
                open = if (current != null && conversation != null) current.copy(messages = conversation.messages, sorting = conversation.sorting, priority = conversation.priority, inInbox = conversation.inInbox, snoozedUntil = conversation.snoozedUntil) else now.open,
            )
        }
        if (_state.value.tabs == tabs) Log.end("tap an account, until its mail shows")
        if (_state.value.open?.run { messages.lastOrNull()?.loaded } == true) Log.end("open a mail, until its text shows")
        Log.end("open the app, until the inbox shows")
    }

    private fun names(words: String) = _state.value.contacts?.named(words).orEmpty()

    // ---- Priority and Other ----

    private fun updatePriority(change: (PriorityState) -> PriorityState) = _state.update { it.copy(priority = change(it.priority)) }

    private suspend fun lookForModel() {
        val (size, downloaded) = withContext(io) { priority.size().toLong() to priority.downloaded().toLong() }
        updatePriority { it.copy(size = size, downloaded = downloaded) }
    }

    /** Puts new mail where it belongs, a few messages at a time, so that the first are on screen soon. */
    private fun sortByPriority() {
        val now = _state.value.priority
        if (!now.ready || now.error != null) return
        sortAgain = true
        if (sorting?.isActive == true) return
        sorting = viewModelScope.launch {
            try {
                while (sortAgain) {
                    sortAgain = false
                    if (!withContext(io) { priority.waiting() }) continue
                    unloading?.cancel()
                    val more = withContext(io) { Log.timed("priority: sort a few") { priority.sort(SORTED_AT_ONCE) } }
                    updatePriority { it.copy(sorting = more) }
                    reload() // which comes back here
                }
            } catch (e: MailException) {
                updatePriority { it.copy(error = e) }
            }
            updatePriority { it.copy(sorting = false) }
            // It takes a moment to open, and the user may be moving several.
            unloading?.cancel()
            unloading = viewModelScope.launch {
                delay(30_000)
                withContext(io) { priority.unload() }
            }
        }
    }

    /** Both pages are there already, so this never waits. */
    fun showOther(other: Boolean) {
        Log.begin("switch Priority and Other")
        _state.update { it.copy(other = other) }
    }

    fun downloadModel() {
        if (downloading?.isActive == true) return
        downloading = viewModelScope.launch {
            updatePriority { it.copy(downloading = true, error = null) }
            val progress = launch {
                while (true) {
                    lookForModel()
                    delay(500)
                }
            }
            val error = try {
                withContext(io) { priority.download() }
                null
            } catch (e: MailException) {
                e
            }
            progress.cancelAndJoin()
            lookForModel()
            updatePriority { it.copy(downloading = false, error = error) }
            reload()
        }
    }

    fun removeModel() {
        viewModelScope.launch {
            val error = try {
                withContext(io) { priority.remove() }
                null
            } catch (e: MailException) {
                e
            }
            lookForModel()
            updatePriority { it.copy(error = error) }
            reload()
        }
    }

    /** Puts a conversation in Priority or Other. Similar mail follows. */
    fun choosePriority(account: Long, thread: String, priority: Boolean, tell: Boolean = true) {
        viewModelScope.launch {
            val before = withContext(io) { mail.choosePriority(account, thread, priority) }
            if (tell) _state.update { it.copy(toast = Toast.Sorted(account, thread, priority, before)) }
            reload()
        }
    }

    // ---- Preview ----

    /** Shows a conversation without marking it as read. */
    fun peek(row: InboxRow, seen: Boolean) {
        peeking?.cancel()
        peeking = viewModelScope.launch {
            Log.begin("preview, until its text shows")
            var peek = Peek(row, seen, inInbox = _state.value.search == null)
            fun show() {
                _state.update { it.copy(peek = peek) }
                if (peek.message?.loaded == true) Log.end("preview, until its text shows")
            }
            suspend fun read() {
                val (message, priority) = withContext(io) { mail.conversation(row.account, row.thread, null).lastOrNull() to mail.priority(row.account, row.thread) }
                val inInbox = withContext(io) { mail.inInbox(row.account, row.thread) }
                peek = peek.copy(message = message, priority = priority.takeIf { _state.value.priority.ready }, inInbox = inInbox)
            }
            // What is stored is there in a moment, so the card opens with it. If a sync is in the way, it opens without.
            val late = launch { delay(150); show() }
            try {
                read()
                late.cancel()
                show()
                withContext(io) { mail.loadConversation(row.account, row.thread) }
                read()
            } catch (_: MailException) {
                // What is stored stays on screen. The sync reports the problem.
            }
            late.cancel()
            peek = peek.copy(loading = false)
            show()
        }
    }

    fun closePeek() {
        peeking?.cancel()
        _state.update { it.copy(peek = null) }
    }

    // ---- Unsubscribing ----

    fun unsubscribe(message: String) {
        val open = _state.value.open ?: return
        fun show(how: Unsubscribing) = _state.update { now ->
            val current = now.open?.takeIf { it.account == open.account && it.thread == open.thread } ?: return@update now
            now.copy(open = current.copy(unsubscribing = current.unsubscribing + (message to how)))
        }
        if (open.unsubscribing[message] in listOf(Unsubscribing.Asking, Unsubscribing.Asked)) return
        show(Unsubscribing.Asking)
        viewModelScope.launch {
            try {
                withContext(io) { mail.unsubscribe(open.account, open.thread, message) }
                show(Unsubscribing.Asked)
                reload()
                syncs[open.account]?.join() // a sync that started earlier would miss the message, if it took one
                sync(open.account)
            } catch (_: MailException) {
                show(Unsubscribing.Failed)
            }
        }
    }

    // ---- Invitations ----

    /** Tells the one who invited whether the user comes. */
    fun answerInvitation(message: String, answer: Answer) {
        val open = _state.value.open ?: return
        val invitation = open.messages.find { it.id == message }?.invitation ?: return
        if (open.answering[message] == AnswerState.Sending) return
        fun show(how: AnswerState?) = _state.update { now ->
            val current = now.open?.takeIf { it.account == open.account && it.thread == open.thread } ?: return@update now
            now.copy(open = current.copy(answering = if (how == null) current.answering - message else current.answering + (message to how)))
        }
        show(AnswerState.Sending)
        viewModelScope.launch {
            val app = getApplication<Application>()
            val title = invitation.title.ifEmpty { app.getString(R.string.event) }
            // Without a comma or quotes around the title, because other programs look at how it begins.
            val (subject, text) = when (answer) {
                Answer.YES -> R.string.accepted_subject to R.string.accepted_text
                Answer.MAYBE -> R.string.maybe_subject to R.string.maybe_text
                Answer.NO -> R.string.declined_subject to R.string.declined_text
            }
            try {
                withContext(io) { mail.answerInvitation(open.account, open.thread, message, answer, app.getString(subject, title), app.getString(text, title, eventTime(app, invitation))) }
                reload()
                show(null)
                syncs[open.account]?.join() // a sync that started earlier would miss the message
                sync(open.account)
            } catch (e: MailException) {
                Log.write("an invitation could not be answered: ${e.javaClass.simpleName}")
                show(AnswerState.Failed)
            }
        }
    }

    // ---- Contacts ----

    /** Reads them again, because they may have changed while the getApplication() was not on screen. */
    fun readContacts() {
        viewModelScope.launch {
            val contacts = withContext(io) { if (Contacts.on(getApplication())) Contacts.read(getApplication()) else null }
            _state.update { it.copy(contacts = contacts, offerContacts = Contacts.undecided(getApplication())) }
        }
    }

    fun useContacts(on: Boolean) {
        Contacts.choose(getApplication(), on)
        readContacts()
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
            if (_state.value.priority.ready) updatePriority { it.copy(error = null) } // tries that again too
            withContext(io) { mail.accounts() }.map { sync(it.id) }.joinAll()
            _state.update { it.copy(refreshing = false) }
        }
    }

    private fun sync(account: Long): Job {
        syncs[account]?.takeIf { it.isActive }?.let { return it }
        return viewModelScope.launch {
            val problem = try {
                var shown = 0L
                do {
                    val more = withContext(io) { mail.sync(account) }
                    // Reading a large inbox takes a while, so not after every page of it.
                    if (!more || System.nanoTime() - shown > 2_000_000_000) {
                        reload()
                        shown = System.nanoTime()
                    }
                } while (more)
                null
            } catch (e: MailException) {
                e
            }
            _state.update {
                if (problem == null) it.copy(problems = it.problems - account, checked = System.currentTimeMillis() / 1000) else it.copy(problems = it.problems + (account to problem))
            }
            // An answer that came in while the conversation is open has no text yet.
            _state.value.open?.takeIf { open -> problem == null && open.account == account && !open.loading && open.messages.any { !it.loaded } }?.let { load(it.account, it.thread) }
        }.also { syncs[account] = it }
    }

    /** Changes storage at once, then tells the server. */
    private fun act(account: Long?, change: () -> Unit) {
        viewModelScope.launch {
            try {
                withContext(io) { Log.timed("change mail") { change() } }
            } catch (e: MailException) {
                Log.write("an action failed: ${e.javaClass.simpleName}")
                _state.update { if (account != null) it.copy(problems = it.problems + (account to e)) else it.copy(toast = Toast.Note(R.string.action_failed)) }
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

    /** Null shows the unified inbox. */
    fun showTab(account: Long?) = showTabs { setOfNotNull(account) }

    /** Adds an account to those shown, or takes it away. */
    fun toggleTab(account: Long) = showTabs { if (account in it) it - account else it + account }

    private fun showTabs(change: (Set<Long>) -> Set<Long>) {
        seenLimit = PAGE
        Log.begin("tap an account, until its mail shows")
        _state.update { it.copy(tabs = change(it.tabs)) }
        viewModelScope.launch { reload() }
    }

    fun loadMoreSeen() {
        if (_state.value.pageSeen.size < seenLimit) return
        seenLimit += PAGE
        viewModelScope.launch { reload() }
    }

    /** Lists at least so many of the read ones, for a jump far down. Returns when they are there. */
    suspend fun loadSeen(count: Int) {
        if (count <= seenLimit) return
        seenLimit = count + PAGE
        viewModelScope.launch { reload() }.join()
    }

    /** Back at the top there is no need for thousands of rows, which every change reads again. */
    fun seenAtTop() {
        if (seenLimit <= MOST_KEPT) return
        seenLimit = PAGE
        viewModelScope.launch { reload() }
    }

    /** When everything that is or could be listed as read was received, newest first, in seconds since 1970. */
    suspend fun seenTimes(): List<Long> = with(_state.value) {
        try {
            withContext(io) { Log.timed("inbox: times for the fast scroll") { mail.seenTimes(tabs.toList(), if (halves == null) null else !other) } }
        } catch (e: MailException) {
            Log.write("the times could not be read: ${e.javaClass.simpleName}")
            emptyList()
        }
    }

    fun markSeen(row: InboxRow, seen: Boolean = true) = act(row.account) { mail.markSeen(row.account, row.thread, seen) }

    fun swipe(row: InboxRow, swipe: Swipe, seen: Boolean) = when (swipe) {
        Swipe.Archive -> archive(row.account, row.thread)
        Swipe.Delete -> delete(row.account, row.thread)
        Swipe.Read -> markSeen(row, !seen)
        Swipe.Snooze -> chooseSnooze(row.account, row.thread)
        Swipe.Spam -> markSpam(row.account, row.thread)
        Swipe.None -> Unit
    }

    fun showSnoozed(show: Boolean) = _state.update { it.copy(showSnoozed = show, listTabs = emptySet()) }

    /** Asks until when. */
    fun chooseSnooze(account: Long, thread: String) = _state.update { now ->
        now.copy(snoozing = Snoozing(account, thread, now.snoozed.find { it.row.account == account && it.row.thread == thread }?.until))
    }

    fun stopChoosing() = _state.update { it.copy(snoozing = null) }

    /** Takes the conversation that was asked about out of the inbox until then, or with null puts it back. */
    fun snooze(until: Long?) {
        val (account, thread, before) = _state.value.snoozing ?: return
        // An open one that comes back can stay on screen.
        _state.update { it.copy(snoozing = null, open = if (until == null) it.open else null) }
        snooze(account, thread, until, if (until == null) Toast.Note(R.string.back_in_inbox) else Toast.Snoozed(account, thread, until, before))
    }

    private fun snooze(account: Long, thread: String, until: Long?, toast: Toast?) {
        viewModelScope.launch {
            withContext(io) { mail.snooze(account, thread, until) }
            reload()
            if (toast != null) _state.update { it.copy(toast = toast) }
        }
    }

    fun markAllSeen() {
        val tabs = _state.value.tabs
        val half = _state.value.run { if (halves == null) null else !other }
        act(tabs.singleOrNull()) {
            val undo = mail.markAllSeen(tabs.toList(), half)
            _state.update { it.copy(toast = Toast.Read(undo)) }
        }
    }

    fun showGroup(group: Category?) {
        _state.update { it.copy(group = group, grouped = emptyList(), loadingList = group != null) }
        if (group != null) viewModelScope.launch {
            reload()
            _state.update { it.copy(loadingList = false) }
        }
    }

    /** Only what is on screen, and not what arrived a moment ago. */
    fun markGroupSeen() {
        val rows = _state.value.grouped
        showGroup(null)
        act(null) {
            val undo = mail.markTheseSeen(rows)
            _state.update { it.copy(toast = Toast.Read(undo)) }
        }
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

    /** Always loads the pictures in mail from this address, or no longer. */
    fun alwaysShowImages(address: String, always: Boolean) {
        _state.update { now ->
            val shown = now.open?.run { copy(messages = messages.map { if (it.address.equals(address, true) && !it.possibleSpam) it.copy(showImages = always) else it }) }
            now.copy(open = shown)
        }
        viewModelScope.launch {
            withContext(io) { mail.showImages(address, always) }
            reload()
        }
    }

    fun archive(account: Long, thread: String) = remove(account, Move.Archived) { mail.archive(account, thread) }

    fun delete(account: Long, thread: String, from: Folder? = null) = remove(account, Move.Deleted) { mail.delete(account, thread, from) }

    fun markSpam(account: Long, thread: String, from: Folder? = null) = remove(account, Move.Spam) { mail.markSpam(account, thread, from) }

    /** Moves the open conversation to a folder with this name. */
    fun move(to: Folder, name: String) {
        val open = _state.value.open ?: return
        remove(open.account, Move.Filed, name = name) { mail.moveTo(open.account, open.thread, open.from, to) }
    }

    /** The conversation goes to the inbox. When it is there already, it stays open. */
    fun markNotSpam(account: Long, thread: String) =
        remove(account, Move.NotSpam, close = _state.value.open?.spam == true) { mail.markNotSpam(account, thread) }

    private fun remove(account: Long, how: Move, close: Boolean = true, name: String = "", change: () -> Undo) {
        if (close) _state.update { it.copy(open = null) }
        act(account) {
            val undo = change()
            if (!undo.isEmpty()) _state.update { it.copy(toast = Toast.Moved(how, undo, to = name)) }
        }
    }

    fun undo(toast: Toast) {
        dismiss(toast)
        when (toast) {
            is Toast.Moved -> act(null) { mail.undo(toast.undo) }
            is Toast.Read -> act(null) { mail.undo(toast.undo) }
            is Toast.Sending -> openDraft(toast.draft)
            is Toast.Scheduled -> openDraft(toast.draft)
            is Toast.Snoozed -> snooze(toast.account, toast.thread, toast.before, null)
            is Toast.Sorted -> viewModelScope.launch {
                withContext(io) { mail.choosePriority(toast.account, toast.thread, toast.before) }
                reload()
            }
            is Toast.AlreadySent, is Toast.Note -> Unit
        }
    }

    fun dismiss(toast: Toast) = _state.update { if (it.toast === toast) it.copy(toast = null) else it }

    // ---- Search ----

    fun showSearch() {
        searchText = ""
        _state.update { it.copy(search = Search()) }
    }

    fun closeSearch() {
        stopSearching()
        _state.update { it.copy(search = null) }
    }

    /** The servers stop too, as soon as they can. */
    private fun stopSearching() {
        searching?.cancel()
        mail.stopSearching()
    }

    fun searchIn(account: Long?) {
        _state.update { it.copy(search = it.search?.copy(account = account)) }
        lookUpSender()
    }

    /** Looks for people who wrote mail in the accounts being searched, while the user types `from:`. */
    private fun lookUpSender() {
        lookup?.cancel()
        val (text, account) = searchText to _state.value.search?.account
        val typed = typedSender(text)
        fun show(people: List<String>) = _state.update { it.copy(search = it.search?.copy(people = people)) }
        if (typed == null) return show(emptyList())
        lookup = viewModelScope.launch {
            val contacts = _state.value.contacts
            val found = withContext(io) { Log.timed("search: complete the sender") { mail.authors(typed, account, contacts?.starting(typed).orEmpty()) } }
            val people = found.map { person -> bareAddress(person).let { address -> contacts?.get(address)?.let { formatAddress(it.name, address) } ?: person } }
            show(people.filter { !bareAddress(it).equals(typed, true) })
        }
    }

    /** Shows what is on the phone at once, and lets the servers look through the rest once the user stops typing. */
    fun search(text: String, attached: Boolean = _state.value.search?.attached == true) = search(text, attached, again = false)

    /** Asks the servers again that did not answer. */
    fun searchAgain() {
        val now = _state.value.search ?: return
        if (!now.busy && now.failed.isNotEmpty()) search(searchText, now.attached, again = true)
    }

    private fun search(text: String, attached: Boolean, again: Boolean) {
        searchText = text
        lookUpSender()
        val words = text.trim()
        val before = _state.value.search ?: return
        if (!again && before.words == words && before.attached == attached) return
        val asked = _state.value.accounts.filter { !again || it.id in before.failed }
        stopSearching()
        val ask = attached || withoutEmptySender(words).length > 1
        _state.update { it.copy(search = it.search?.copy(words = words, attached = attached, onServer = if (again) before.onServer else emptyMap(), failed = emptySet(), busy = ask)) }
        fun update(change: (Search) -> Search) = _state.update { now ->
            now.copy(search = now.search?.let { if (it.words == words && it.attached == attached) change(it) else it })
        }
        searching = viewModelScope.launch {
            suspend fun look() {
                val onServer = _state.value.search?.onServer ?: return
                val rows = withContext(io) { Log.timed("search: on the phone") { mail.search(words, attached, onServer, names(words)) } }
                update { if (it.onServer == onServer) it.copy(rows = rows) else it }
            }
            look()
            if (!ask) return@launch
            if (!again) delay(SEARCH_DELAY)
            asked.map { account ->
                launch {
                    searches.getOrPut(account.id) { Mutex() }.withLock {
                        try {
                            val found = withContext(io) { Log.timed("search: on the server") { mail.searchServer(account.id, words, attached) } }
                            update { it.copy(onServer = it.onServer + (account.id to found)) }
                        } catch (_: MailException) {
                            update { it.copy(failed = it.failed + account.id) }
                        }
                    }
                    look()
                }
            }.joinAll()
            update { it.copy(busy = false) }
        }
    }

    // ---- Folders ----

    private var folderLoading: Job? = null
    /** Up to where the open folder was downloaded, for each account that has more. */
    private var reached = emptyMap<Long, Long>()
    /** Accounts whose next page is missing. */
    private var unasked = emptySet<Long>()
    private var folderLimit = FOLDER_PAGE

    fun showFolder(folder: Folder) {
        folderLoading?.cancel()
        reached = emptyMap()
        folderLimit = FOLDER_PAGE
        unasked = when (folder) {
            is Folder.Own -> setOf(folder.account)
            else -> _state.value.accounts.map { it.id }.toSet()
        }
        _state.update { it.copy(folder = OpenFolder(folder), listTabs = emptySet()) }
        loadFolder(folder, unasked)
    }

    /** Shows older mail, or asks again for what could not be loaded. */
    fun loadMoreOfFolder() {
        val open = _state.value.folder ?: return
        if (open.loading) return
        if (open.rows.size >= folderLimit) {
            folderLimit += FOLDER_PAGE
            viewModelScope.launch { reload() }
            return
        }
        val shown = among(_state.value.listTabs)
        // Only those that hold the others up.
        val next = (unasked intersect shown).ifEmpty { reached.filterKeys(shown::contains).run { filterValues { it == values.max() }.keys } }
        if (next.isEmpty()) return
        unasked = unasked + next
        _state.update { it.copy(folder = open.copy(loading = true, failed = false)) }
        loadFolder(open.folder, next)
    }

    /** The accounts that these tabs show. */
    private fun among(tabs: Set<Long>) = tabs.ifEmpty { (reached.keys + unasked) }

    private fun loadFolder(folder: Folder, of: Set<Long>) {
        folderLoading = viewModelScope.launch {
            reload()
            of.map { account ->
                launch {
                    try {
                        val next = withContext(io) { Log.timed("folder: load a page") { mail.loadFolder(account, folder, reached[account]) } }
                        reached = if (next == null) reached - account else reached + (account to next)
                        unasked = unasked - account
                    } catch (e: MailException) {
                        _state.update { it.copy(problems = it.problems + (account to e)) }
                    }
                }
            }.joinAll()
            reload()
            folderLoaded()
        }
    }

    private fun folderLoaded() = _state.update { now ->
        val shown = among(now.listTabs)
        now.copy(folder = now.folder?.run { copy(loading = false, failed = unasked.any(shown::contains), more = reached.keys.any(shown::contains) || rows.size >= folderLimit) })
    }

    fun closeFolder() {
        folderLoading?.cancel()
        _state.update { it.copy(folder = null) }
    }

    // ---- Settings ----

    fun showSettings(show: Boolean) = _state.update { it.copy(showSettings = show) }

    fun showInboxSettings(show: Boolean) = _state.update { it.copy(showInboxSettings = show) }

    fun showAppearance(show: Boolean) = _state.update { it.copy(showAppearance = show) }

    fun choose(look: Look) {
        look.save(getApplication())
        _state.update { it.copy(look = look) }
    }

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
        _state.update { it.copy(log = if (show) "" else null, measuring = Log.measuring) }
        if (show) viewModelScope.launch {
            val text = withContext(io) { Log.read() + Log.measurements(mail) }
            _state.update { if (it.log != null) it.copy(log = text) else it }
        }
    }

    fun clearLog() {
        viewModelScope.launch {
            withContext(io) { Log.clear() }
            showLog(true)
        }
    }

    fun measure(on: Boolean) {
        _state.update { it.copy(measuring = on) }
        viewModelScope.launch {
            withContext(io) { Log.measure(getApplication(), on) }
            showLog(true)
        }
    }

    fun shareLog() {
        val text = _state.value.log ?: return
        viewModelScope.launch { withContext(io) { Log.share(getApplication(), text) } }
    }

    fun editAccount(id: Long?) = _state.update { it.copy(editing = id) }

    fun saveAccount(account: Account) {
        // Shown at once, even while a sync keeps the storage busy.
        _state.update { now -> now.copy(editing = null, accounts = now.accounts.map { if (it.id == account.id) account else it }) }
        viewModelScope.launch {
            try {
                withContext(io) {
                    mail.updateAccount(account.id, account.name, account.color, account.inUnified)
                    mail.setSorting(account.id, account.sorting)
                    mail.setPriority(account.id, account.priority)
                    mail.setWriting(account.id, account.senderName, account.signature)
                }
                Log.write("account ${account.id} saved, color ${account.color}")
            } catch (e: MailException) {
                Log.write("account ${account.id} not saved: ${e.javaClass.simpleName}")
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
        it.copy(delivery = if (show) Delivery.of(getApplication()) else null, onlyPrimary = Delivery.onlyPrimary(getApplication()), onlyPriority = Delivery.onlyPriority(getApplication()))
    }

    fun notifyOnlyPrimary(on: Boolean) {
        Delivery.setOnlyPrimary(getApplication(), on)
        _state.update { it.copy(onlyPrimary = on) }
    }

    fun notifyOnlyPriority(on: Boolean) {
        Delivery.setOnlyPriority(getApplication(), on)
        _state.update { it.copy(onlyPriority = on) }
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
                if (mail.accounts().any { it.id == account }) mail.conversation(account, thread, null).lastOrNull() else null
            } ?: return@launch
            stopAdding()
            _state.update { it.copy(folder = null, search = null, group = null, showDrafts = false, showSnoozed = false, snoozing = null, delivery = null, showSettings = false, showInboxSettings = false, showAppearance = false, log = null, editing = null) }
            open(account, thread, newest.subject)
        }
    }

    // ---- Conversation ----

    fun open(row: InboxRow) = open(row.account, row.thread, row.subject)

    private fun open(account: Long, thread: String, subject: String) {
        val from = _state.value.run { folder?.folder.takeIf { search == null } }
        Log.begin("open a mail, until its text shows")
        peeking?.cancel()
        _state.update { it.copy(open = OpenConversation(account, thread, subject, from, inInbox = it.search == null && from == null), peek = null, toast = null) }
        if (_state.value.open?.setAside == false) act(account) { mail.markSeen(account, thread, true) }
        viewModelScope.launch {
            reload()
            load(account, thread)
            _state.update { now ->
                val open = now.open
                if (open?.thread == thread && open.account == account) now.copy(open = open.copy(loading = false)) else now
            }
        }
    }

    private suspend fun load(account: Long, thread: String) {
        try {
            withContext(io) { mail.loadConversation(account, thread) }
            reload()
        } catch (_: MailException) {
            // What is stored stays on screen. The sync reports the problem.
        }
    }

    fun closeConversation() = _state.update { it.copy(open = null) }

    // ---- Files ----

    /** Downloads a file unless it is here already, and returns it, or null when that failed. */
    private suspend fun file(open: OpenConversation, message: String, index: Int, attachment: Attachment): File? {
        val key = FileKey(message, index)
        fun show(state: FileState?) = _state.update { now ->
            val current = now.open?.takeIf { it.account == open.account && it.thread == open.thread } ?: return@update now
            now.copy(open = current.copy(files = if (state == null) current.files - key else current.files + (key to state)))
        }
        val file = withContext(io) { Files.place(getApplication(), open.account, message, index, attachment.name) }
        if (withContext(io) { file.exists() }) return file
        show(FileState.Loading)
        return try {
            withContext(io) { Log.timed("download a file") { mail.saveAttachment(open.account, open.thread, message, index.toUInt(), file.path) } }
            show(null)
            file
        } catch (_: MailException) {
            show(FileState.Failed)
            null
        }
    }

    fun openFile(message: String, index: Int, attachment: Attachment) {
        val open = _state.value.open ?: return
        if (open.files[FileKey(message, index)] == FileState.Loading) return
        viewModelScope.launch {
            val file = file(open, message, index, attachment) ?: return@launch
            // Not when the user has moved on to something else.
            _state.update { now ->
                val current = now.open?.takeIf { it.account == open.account && it.thread == open.thread } ?: return@update now
                now.copy(open = current.copy(fileToOpen = FileToOpen(file, Files.kind(attachment))))
            }
        }
    }

    fun fileOpened(worked: Boolean) = _state.update {
        it.copy(open = it.open?.copy(fileToOpen = null), toast = if (worked) it.toast else Toast.Note(R.string.file_no_app))
    }

    fun saveFile(message: String, index: Int, attachment: Attachment, to: Uri) {
        val open = _state.value.open ?: return
        viewModelScope.launch {
            val file = file(open, message, index, attachment)
            val saved = withContext(io) {
                if (file == null) Files.discard(getApplication(), to)
                file != null && Files.save(getApplication(), file, to)
            }
            _state.update { it.copy(toast = Toast.Note(if (saved) R.string.file_saved else R.string.file_not_saved)) }
        }
    }

    // ---- Writing ----

    fun showDrafts(show: Boolean) = _state.update { it.copy(showDrafts = show, listTabs = emptySet()) }

    /** Chooses the account to show in the drafts, the snoozed mail or a folder. */
    fun showListTab(account: Long?) = showListTabs { setOfNotNull(account) }

    fun toggleListTab(account: Long) = showListTabs { if (account in it) it - account else it + account }

    private fun showListTabs(change: (Set<Long>) -> Set<Long>) {
        folderLimit = FOLDER_PAGE
        // No more is asked for until it is known what there is of these.
        _state.update { it.copy(listTabs = change(it.listTabs), folder = it.folder?.copy(loading = true, more = false, failed = false)) }
        if (_state.value.folder != null) viewModelScope.launch {
            reload()
            if (folderLoading?.isActive != true) folderLoaded() // otherwise that does it
        }
    }

    fun compose() {
        val from = _state.value.run { accounts.firstOrNull { it.id in tabs }?.id }
        startWriting({ mail.newDraft(from) })
    }

    fun reply(all: Boolean) {
        val open = _state.value.open ?: return
        replyTo(open.account, open.thread, all)
    }

    fun replyTo(account: Long, thread: String, all: Boolean) = startWriting({ mail.reply(account, thread, all, Intro(getApplication())) })

    /** Opens a draft, or stops a message that is waiting to be sent. */
    fun openDraft(id: Long) = startWriting({ mail.takeBack(id) })

    private fun startWriting(find: () -> Draft?, then: (Draft) -> Unit = {}) {
        if (composing != null || opening) return // tapped twice
        opening = true
        viewModelScope.launch {
            val draft = try {
                writing.withLock { // a draft closed a moment ago is saved first
                    withContext(io) {
                        val known = mail.drafts().map { it.id }
                        find()?.let { Composing(it, untouched = it.id !in known) }
                    }
                }
            } catch (e: MailException) {
                Log.write("a draft could not be opened: ${e.javaClass.simpleName}")
                _state.update { it.copy(toast = Toast.Note(R.string.action_failed)) }
                return@launch
            } finally {
                opening = false
            }
            if (draft == null) _state.update { it.copy(toast = Toast.AlreadySent()) }
            composing = draft
            draft?.let { then(it.draft) }
            reload()
        }
    }

    fun write(change: (Draft) -> Draft) {
        val now = composing?.takeUnless { it.sending } ?: return
        composing = now.copy(draft = change(now.draft), untouched = false, saved = false, error = null, tooLarge = emptyList(), unreadable = emptyList())
        autosave?.cancel()
        autosave = viewModelScope.launch {
            delay(600)
            store()
        }
    }

    fun attach(files: List<Uri>) {
        val id = composing?.takeUnless { it.sending || files.isEmpty() }?.draft?.id ?: return
        composing = composing?.copy(untouched = false, error = null, tooLarge = emptyList(), unreadable = emptyList())
        attach(id, files.map { uri -> { Files.take(getApplication(), uri, mostSent().toLong()) } })
    }

    /** Adds what [files] bring, one after the other. They run in the background. */
    private fun attach(id: Long, files: List<() -> Files.Picked>) {
        if (files.isEmpty()) return
        fun show(change: (Composing) -> Composing) { composing = composing?.let { if (it.draft.id == id) change(it) else it } }
        attaching += id to (attaching[id] ?: 0) + 1
        viewModelScope.launch {
            for (file in files) {
                if (id in discarded) break
                val picked = withContext(io) { file() }
                var tooLarge = picked.tooLarge
                val added = picked.copy?.let { copy ->
                    try {
                        writing.withLock { withContext(io) { mail.attach(id, picked.name, picked.kind, copy.path) } }
                    } catch (e: MailException) {
                        tooLarge = e is MailException.TooLarge
                        null
                    } finally {
                        if (!picked.kept) withContext(NonCancellable + io) { copy.delete() }
                    }
                }
                show {
                    when {
                        // The draft may have been closed and opened again meanwhile, and then it has the file.
                        added != null -> it.copy(draft = it.draft.copy(files = it.draft.files.filter { file -> file.id != added.id } + added))
                        tooLarge -> it.copy(tooLarge = it.tooLarge + picked.name)
                        else -> it.copy(unreadable = it.unreadable + picked.name)
                    }
                }
            }
            val left = (attaching[id] ?: 1) - 1
            if (left > 0) attaching += id to left else attaching -= id
            reload()
        }
    }

    /** Passes on the newest message, with its files. */
    fun forward() {
        val open = _state.value.open ?: return
        val message = open.messages.lastOrNull() ?: return
        startWriting({ mail.forward(open.account, open.thread, message.id, Intro(getApplication())) }) { draft ->
            attach(draft.id, message.attachments.mapIndexed { index, file -> {
                fun picked(copy: File?, tooLarge: Boolean = false) = Files.Picked(file.name, Files.kind(file), copy, tooLarge, kept = true)
                val place = Files.place(getApplication(), open.account, message.id, index, file.name)
                try {
                    if (file.size > mostSent()) picked(null, tooLarge = true) else {
                        if (!place.exists()) mail.saveAttachment(open.account, open.thread, message.id, index.toUInt(), place.path)
                        picked(place)
                    }
                } catch (_: MailException) {
                    picked(null)
                }
            } })
        }
    }

    /** Starts a message with what another app handed over. */
    fun share(shared: Shared) {
        viewModelScope.launch {
            _state.first { it.ready }
            while (opening || composing?.sending == true) delay(20)
            closeDraft() // keeps it
            if (_state.value.accounts.isEmpty()) return@launch _state.update { it.copy(toast = Toast.Note(R.string.share_no_account)) }
            stopAdding()
            startWriting({ mail.newDraft(_state.value.run { accounts.firstOrNull { it.id in tabs }?.id }) }) {
                if (shared.text.isNotEmpty() || shared.subject.isNotEmpty() || shared.to.isNotEmpty()) write { it.copy(to = shared.to, subject = shared.subject, body = shared.text + it.body) }
                attach(shared.files)
            }
        }
    }

    fun detach(file: Long) {
        val now = composing?.takeUnless { it.sending } ?: return
        composing = now.copy(draft = now.draft.copy(files = now.draft.files.filter { it.id != file }), tooLarge = emptyList(), unreadable = emptyList())
        viewModelScope.launch { writing.withLock { withContext(io) { mail.detach(file) } } }
    }

    /** Looks for people whose name or address starts with what is being typed. */
    fun lookUp(typed: String) {
        lookup?.cancel()
        lookup = viewModelScope.launch {
            val found = if (typed.isBlank()) emptyList() else withContext(io) {
                val people = mail.people(typed)
                _state.value.contacts?.complete(typed, people) ?: people
            }
            composing = composing?.copy(people = found)
        }
    }

    /** The app leaves the screen, and may not come back. */
    fun saveDraftNow() {
        if (composing?.untouched != false) return
        autosave?.cancel()
        viewModelScope.launch { store() }
        storeInBackground(DRAFT_REST)
    }

    /** Puts drafts on the server as they are here now. */
    private suspend fun storeDrafts() {
        val accounts = withContext(io) { mail.accountsWithChangedDrafts() }
        if (accounts.isNotEmpty()) storeInBackground(0)
        for (account in accounts) viewModelScope.launch {
            syncs[account]?.join() // a sync that started earlier may have missed it
            sync(account)
        }
    }

    override fun onCleared() {
        composing?.let { mail.closeDraft(it.draft.id) }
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
            writing.withLock {
                withContext(io) {
                    mail.saveDraft(now.draft)
                    mail.closeDraft(now.draft.id)
                }
            }
            reload()
            storeDrafts()
        }
    }

    fun discardDraft() {
        val now = composing?.takeUnless { it.sending } ?: return
        autosave?.cancel()
        composing = null
        discarded += now.draft.id
        viewModelScope.launch {
            writing.withLock { withContext(io) { mail.discardDraft(now.draft.id) } }
            reload()
            storeDrafts()
        }
    }

    /** Sends it now, or [at] a time, in milliseconds since 1970. */
    fun send(at: Long? = null) {
        val now = composing?.takeUnless { it.sending || it.draft.id in attaching } ?: return
        autosave?.cancel()
        composing = now.copy(sending = true, error = null)
        viewModelScope.launch {
            try {
                writing.withLock { withContext(io) { mail.sendLater(now.draft, (at?.minus(System.currentTimeMillis())?.coerceAtLeast(0) ?: SEND_DELAY).toULong()) } }
            } catch (e: MailException) {
                composing = now.copy(untouched = false, error = e)
                return@launch
            }
            if (at == null) sendInBackground(SEND_DELAY)
            composing = null
            if (at != null) {
                _state.update { it.copy(open = null, toast = Toast.Scheduled(now.draft.id, at)) }
                return@launch reload() // sets the time to wake up
            }
            val account = _state.value.accounts.firstOrNull { it.id == now.draft.account }?.name.orEmpty()
            _state.update { it.copy(open = null, toast = Toast.Sending(now.draft.id, account)) }
            reload()
            delay(SEND_DELAY + 50)
            syncs[now.draft.account]?.join() // a sync that started earlier would miss the message
            sync(now.draft.account)
        }
    }

    /** Changes when a message goes out that waits for its time. Null sends it now. */
    fun reschedule(draft: Draft, at: Long?) {
        viewModelScope.launch {
            val waits = withContext(io) { mail.reschedule(draft.id, at ?: System.currentTimeMillis()) }
            if (waits && at == null) sendInBackground(0)
            _state.update { it.copy(toast = if (!waits) Toast.AlreadySent() else at?.let { Toast.Scheduled(draft.id, at) }) }
            reload()
            if (waits && at == null) {
                syncs[draft.account]?.join() // as in `send`
                sync(draft.account)
            }
        }
    }

    // ---- Accounts ----

    fun removeAccount(id: Long) {
        editAccount(null)
        act(null) {
            mail.removeAccount(id)
            Files.forgetAll(getApplication())
            _state.update { it.copy(problems = it.problems - id) }
            arrangeDelivery()
        }
    }

    private fun usedColors() = _state.value.accounts.map { it.color.toInt() }

    fun startAdding() = _state.update { it.copy(adding = AddAccount(color = AccountColor.free(usedColors()), google = googleClient.isNotEmpty()), toast = null) }

    /** For an account that the server no longer lets in. Its mail and settings stay. */
    fun signInAgain(account: Account) {
        startAdding()
        edit { it.copy(address = account.username, again = true) }
        nextStep()
    }

    /** Google's page to open, or null when that is not possible now. */
    fun startInBrowser(): String? {
        val form = _state.value.adding?.takeIf { it.inBrowser && !it.busy } ?: return null
        edit { it.copy(error = null) }
        return GoogleSignIn.start(getApplication(), googleClient, form.address.trim(), form.foundServer, form.again)
    }

    /** The browser came back with an answer. */
    fun finishInBrowser(answer: String) {
        val pending = GoogleSignIn.answered(getApplication(), answer) ?: return
        signingIn?.cancel()
        signingIn = viewModelScope.launch {
            // Android may have closed the app meanwhile, and the form with it.
            _state.first { it.ready }
            if (_state.value.adding == null) startAdding()
            edit { it.copy(step = 2, address = pending.address, foundServer = pending.server, username = pending.address, google = true, appPassword = false, again = pending.again, busy = true, error = null) }
            try {
                signedIn(withContext(io) { finishInBrowser(pending.started, answer, pending.server) }, inBrowser = true)
            } catch (e: MailException) {
                Log.write("signing in with the browser: ${e.javaClass.simpleName}")
                edit { it.copy(error = e) }
            }
            edit { it.copy(busy = false) }
        }
    }

    /** Goes on to the last step, unless the account is here already. */
    private suspend fun signedIn(login: SignIn, inBrowser: Boolean = false) {
        val form = _state.value.adding ?: return
        val known = if (form.again || inBrowser) withContext(io) { mail.renew(login) } else null
        if (known != null) {
            stopAdding()
            _state.update { it.copy(problems = it.problems - known, toast = Toast.Note(R.string.signed_in_again)) }
            arrangeDelivery()
            sync(known)
            return
        }
        // In the browser, another account can be chosen than the one that was typed.
        val address = if (inBrowser) login.username() else form.address
        val name = address.substringAfter('@').substringBefore('.').replaceFirstChar { it.uppercase() }
        edit { it.copy(step = 3, address = address, password = "", signIn = login, found = login.accounts(), name = name) }
    }

    fun stopAdding() {
        stopWaiting()
        GoogleSignIn.forget(getApplication())
        _state.update { it.copy(adding = null) }
    }

    /** What the server answers after this does not change the form. An account being saved still is. */
    private fun stopWaiting() {
        if (_state.value.adding?.step != 3) signingIn?.cancel()
    }

    fun edit(change: (AddAccount) -> AddAccount) = _state.update { it.copy(adding = it.adding?.let(change)) }

    fun stepBack() {
        stopWaiting()
        when (_state.value.adding?.step) {
            2 -> edit { if (it.appPassword) it.copy(appPassword = false, password = "", error = null, busy = false) else it.copy(step = 1, password = "", error = null, busy = false) }
            else -> stopAdding()
        }
    }

    fun nextStep() {
        val form = _state.value.adding?.takeUnless { it.busy } ?: return
        edit { it.copy(busy = true, error = null) }
        signingIn = viewModelScope.launch {
            try {
                when (form.step) {
                    1 -> {
                        val server = withContext(io) { findServer(form.address.trim(), form.server) }
                        // Some providers use another name than the address, and say so.
                        val username = server.toUri().getQueryParameter("login")
                        edit { it.copy(step = 2, foundServer = server, username = username ?: form.address.trim()) }
                    }
                    2 -> {
                        if (form.inBrowser) return@launch edit { it.copy(busy = false) } // see `startInBrowser`
                        signedIn(withContext(io) { signIn(form.address.trim(), form.foundServer, form.username.trim(), form.password) })
                    }
                    else -> {
                        withContext(io) { save(form) }
                        reload()
                        syncAll()
                        arrangeDelivery()
                        stopAdding()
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

    private fun save(form: AddAccount) {
        val login = checkNotNull(form.signIn)
        val (own, shared) = form.found.partition { it.personal }
        for (account in own) {
            mail.addAccount(login, account.remoteId, form.name.trim().ifEmpty { account.name }, form.color.toUByte(), form.inAll)
        }
        val used = (usedColors() + form.color).toMutableList()
        for (account in shared.filter { it.remoteId in form.shared }) {
            val color = AccountColor.free(used).also { used += it }
            val name = account.name.substringBefore('@').replaceFirstChar { it.uppercase() }
            mail.addAccount(login, account.remoteId, name, color.toUByte(), form.inAll)
        }
    }

    companion object {
        private const val PAGE = 200
        private const val MOST_KEPT = 1000
        private const val SORTED_AT_ONCE = 10u

        /** Time to press Undo. A little longer than the button is there. */
        const val SEND_DELAY = 7_000L
        /** How long nothing was written before a draft on screen goes to the server. The engine waits that long too. */
        private const val DRAFT_REST = 20_000L
        const val SEARCH_DELAY = 400L
    }
}

private class Intro(private val context: Context) : QuoteIntro {
    override fun line(name: String, at: Long): String {
        val date = Date(at * 1000)
        val day = DateFormat.getLongDateFormat(context).format(date)
        return context.getString(R.string.quote_intro, day, DateFormat.getTimeFormat(context).format(date), name)
    }

    override fun forwarded(from: String, at: Long, subject: String, to: String): String {
        val date = Date(at * 1000)
        val day = DateFormat.getLongDateFormat(context).format(date)
        val intro = context.getString(R.string.forwarded_intro, from, day, DateFormat.getTimeFormat(context).format(date), subject)
        return if (to.isEmpty()) intro else intro + "\n" + context.getString(R.string.forwarded_to, to)
    }
}
