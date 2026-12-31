# Working on Hauspost

## Layout

| Path | What |
| --- | --- |
| `design/` | Screen designs. See `design/README.md`. |
| `core/` | The mail engine in Rust, and the bridge the apps use to call it. |
| `android/` | The Android app. |
| `docs/releasing.md` | How to create the signing key and cut a release. |
| `CHANGELOG.md` | What is new in each version. The release notes come from it. |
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

## Signing in with Google

Google knows apps by a client ID, which is in `GoogleSignIn.kt` and is not a secret. It only works together with the
app ID and the signing key, so an app that you build and sign yourself needs its own:

1. In the [Google Cloud console](https://console.cloud.google.com), make a project and turn on the Gmail API.
2. Set up the consent screen for external users with the scope `https://mail.google.com/`, and publish it. While it is
   only being tested, everyone has to sign in again after seven days.
3. Create a client of the type Android with your app ID and the SHA-1 of your key, and allow a custom URI scheme for it.

Put both the client ID and your app ID there. Builds with another app ID, such as debug builds, only offer app passwords.
