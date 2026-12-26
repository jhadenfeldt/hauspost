# Hauspost

A mail client for Mac and Android with one unified inbox, built to work well with
[Stalwart](https://stalw.art).

**Status:** early. The Android app can read, write, archive and delete mail on Stalwart and other
JMAP servers, and on Gmail, Yahoo and other IMAP servers. It shows what the spam filter suspects, and reports spam back to it. New mail is sorted on the
phone: people first, with updates (receipts, notices, mailing lists) and promotions kept apart
below. Gmail's own tabs decide for Gmail. You can correct it for any sender, and turn off either group, or sorting for one account. It notifies you of new mail, at once if
you like, without Google's services. What swiping does, and the name and color of each account, can
be changed. Touch and hold an account to show several together. If you allow it, names and pictures come
from the phone's contacts, which stay on the phone. It has no attachments yet. The Mac app comes later.

## Plan

- **Shared core** (Rust): JMAP, local storage, sync, offline actions, unified inbox.
- **Mac app** (SwiftUI) and **Android app** (Jetpack Compose) on top of the core,
  with the same look, structure and state.
- Stalwart over JMAP first. IMAP with SMTP works behind the same interface.
- No central service: the apps talk only to your own servers, apart from
  [finding them](#adding-an-account).

## Trial: what matters, and the rest

**Settings > Inbox > Priority (trial)** shows how a small language model would sort your newest mail
into Priority and Other, and what that costs on your phone. The inbox does not use it. The model is
[multilingual-e5-small](https://huggingface.co/intfloat/multilingual-e5-small) (MIT licence), in a
[smaller form](https://huggingface.co/Xenova/multilingual-e5-small). It is downloaded once, when you ask
for it, and runs on the phone. It learns from what you move, and keeps numbers for that, not the text.

## Adding an account

Type your address and Hauspost finds the servers for reading and sending. JMAP is preferred, so a
Stalwart server is used at its best.

- **Gmail** needs an [app password](https://myaccount.google.com/apppasswords), because Google does
  not accept the normal one in mail apps. Everything else is known already. Archiving and deleting
  work as they do in Gmail, and it stores sent mail itself. "All Mail" must be visible to IMAP,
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
