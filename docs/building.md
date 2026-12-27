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
