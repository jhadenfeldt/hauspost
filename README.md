# Hauspost

A mail client for Mac and Android with one unified inbox, built to work well with
[Stalwart](https://stalw.art).

**Status:** early. The Android app can read, write, archive and delete mail on Stalwart and other
JMAP servers. It shows what the spam filter suspects, and reports spam back to it. It can take over
accounts from a settings file of K-9 Mail or Thunderbird for Android. New mail is sorted on the
phone: people first, with updates (receipts, notices, mailing lists) and promotions kept apart
below. You can correct it for any sender, or turn it off. It notifies you of new mail, at once if
you like, without Google's services. What swiping does, and the name and color of each account, can
be changed. It has no attachments yet. The Mac app comes later.

## Plan

- **Shared core** (Rust): JMAP, local storage, sync, offline actions, unified inbox.
- **Mac app** (SwiftUI) and **Android app** (Jetpack Compose) on top of the core,
  with the same look, structure and state.
- Stalwart over JMAP first. Other account types can be added behind the same interface.
- No central service: the apps talk only to your own servers.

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
dev/stalwart.sh up     # http://127.0.0.1:8080, accounts alice, bob and carol @example.org
dev/stalwart.sh down
```

Its passwords are fixed and public. Use it for development only.

## Building

Needs Rust, a JDK (21) and the Android SDK.

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cd core && cargo test                      # add `-- --include-ignored` with the server running
cd android && ./gradlew installDebug       # onto a connected phone
```
