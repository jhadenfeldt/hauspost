# Hauspost

A mail client for Mac and Android with one unified inbox, built to work well with
[Stalwart](https://stalw.art).

**Status:** design done, app not started. There is nothing to install yet.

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
| `dev/stalwart.sh` | Runs a throwaway Stalwart server with test accounts (needs Docker). |

## Development server

```sh
dev/stalwart.sh up     # http://127.0.0.1:8080, accounts alice, bob and carol @example.org
dev/stalwart.sh down
```

Its passwords are fixed and public. Use it for development only.
