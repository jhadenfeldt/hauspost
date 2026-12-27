# Hauspost

A mail client for Mac and Android with one unified inbox, built to work well with
[Stalwart](https://stalw.art).

**Status:** early. The Android app can read, write, archive and delete mail on Stalwart and other
JMAP servers, and on Gmail, Yahoo and other IMAP servers. It shows what the spam filter suspects, and reports spam back to it. New mail is sorted on the
phone: people first, with updates (receipts, notices, mailing lists) and promotions kept apart
below. Gmail's own tabs decide for Gmail. You can correct it for any sender, and turn off either group, or sorting for one account. It notifies you of new mail, at once if
you like, without Google's services. What swiping does, and the name and color of each account, can
be changed. Touch and hold an account to show several together. If you allow it, names and pictures come
from the phone's contacts, which stay on the phone. It searches all accounts, on the phone and on the
server, and completes the sender after `from:`. Attachments can be opened, saved, sent and passed on, and other apps can share
to it. The menu shows Sent, Archive, Trash and Spam of all accounts together, and your own folders, to
which mail can be moved. Drafts are kept on the server too, so you can go on writing in another mail app. Each account can have its own signature and sender name. Images load only when you
ask for them, or always for the senders you choose. It has eight themes, one of them with the colors of your
wallpaper. The Mac app comes later.

## Plan

- **Shared core** (Rust): JMAP, local storage, sync, offline actions, unified inbox.
- **Mac app** (SwiftUI) and **Android app** (Jetpack Compose) on top of the core,
  with the same look, structure and state.
- Stalwart over JMAP first. IMAP with SMTP works behind the same interface.
- No central service: the apps talk only to your own servers, apart from
  [finding them](#adding-an-account).

## Priority and Other

Turn it on in **Settings > Inbox**. The inbox then has two pages: Priority, for what matters
to you, and Other. A small language model on the phone decides, so no mail leaves it. It is
[multilingual-e5-small](https://huggingface.co/intfloat/multilingual-e5-small) (MIT licence), in a
[smaller form](https://huggingface.co/Xenova/multilingual-e5-small), and is downloaded once.

- Press and hold a mail to look at it without marking it as read, and to move it to the other page.
  Similar mail follows. What you move counts most in its own account, and only a little in the others.
- An account can be left out on its page. All its mail is then in Priority.
- New mail in Updates and Promotions stays there. Once read, it is in Other.
- In each account, the newest 200 unread and the newest 200 read messages of the last 30 days are sorted to
  begin with, and then whatever arrives. Older mail is in Other.
- For learning, the app keeps numbers that stand for a mail, not its text. Turning Priority off deletes them.

## Unsubscribing

Newsletters and mailing lists that say how to leave them get an **Unsubscribe** button in the open mail.
It asks first. Then the app does what the sender offers: one request to their server, a message to their
address, or their web page in your browser. There is no button on mail that may be spam, because an answer would
only show that somebody reads it.

## Adding an account

Type your address and Hauspost finds the servers for reading and sending. JMAP is preferred, so a
Stalwart server is used at its best.

- **Gmail** needs an [app password](https://myaccount.google.com/apppasswords), because Google does
  not accept the normal one in mail apps. Everything else is known already. Archiving and deleting
  work as they do in Gmail, and it stores sent mail itself. Labels are folders here. "All Mail" must be visible to IMAP,
  as it is unless you changed that in Gmail's settings.
- **Yahoo** needs an [app password](https://login.yahoo.com/account/security) too, which Yahoo does
  not offer for every account. By default it shows apps only the newest messages of a large folder.
  Hauspost asks for all of them.
- **Other addresses:** Hauspost asks the domain itself. If it has no JMAP server and publishes no settings,
  two public services are asked: [Mozilla's list of mail providers](https://github.com/thunderbird/autoconfig),
  and Cloudflare's DNS for the servers that receive mail for the domain. They see the domain, but never
  your address. No lookup is made when you enter the server yourself.
- Passwords are only sent over encrypted connections to servers with a valid certificate.

## When something goes wrong

**Settings > Log** shows what the app did: connections, commands, syncs, and what Android allowed.
It stays on the phone until you share it, and is there without having to turn anything on. It names
your mail servers and the phone model, but is made to hold no passwords, addresses or mail. Please
look through it before you add it to a public issue.

**Measure times** on the same page notes how long things take, and how many messages each account has. The
table at the end of the log shows it, with what took the most time altogether first. It is off until you turn it on.

## Layout

| Path | What |
| --- | --- |
| `design/` | Screen designs. See `design/README.md`. |
| `core/` | The mail engine in Rust, and the bridge the apps use to call it. |
| `android/` | The Android app. |
| `docs/releasing.md` | How to create the signing key and cut a release. |
| `dev/stalwart.sh` | Runs a throwaway Stalwart server with test accounts (needs Docker). |

## Development server

```sh
dev/stalwart.sh up     # http://127.0.0.1:8080, IMAP at 8993, SMTP at 8465
                       # accounts alice, bob and carol @example.org
dev/stalwart.sh down
```

Its passwords are fixed and public. Use it for development only.

## Building

Needs Rust (1.98 or newer), a JDK (21) and the Android SDK.

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cd core && cargo test                      # add `-- --include-ignored` with the server running
cd android && ./gradlew installDebug       # onto a connected phone
```
