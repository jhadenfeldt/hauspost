# Releasing

## Once: create the signing key

Android installs an update over the app, keeping accounts and settings, only when both
are signed with the same key. The key is created once and never changes.

On a Mac or Linux, with `gh` signed in:

```sh
android/create-signing-key.sh
```

On an Android phone, install [Termux](https://f-droid.org/packages/com.termux/), then:

```sh
termux-setup-storage
pkg update && pkg install gh git openssl-tool
gh auth login
gh repo clone jhadenfeldt/hauspost
bash hauspost/android/create-signing-key.sh
```

**Back up both files it names.** GitHub keeps a copy that nobody can read back.

## Every time

Write what is new for the people who use the app into `CHANGELOG.md`, under a heading with the version.
It becomes the release notes, and there is no release without it.

Then, in the repository's **Actions** tab, choose **Release**, then **Run workflow**, and enter
the version, such as `0.1.0`. Pushing a tag such as `v0.1.0` does the same.

It runs all tests, builds and signs the app, and puts the APK on the **Releases** page, with its checksum
and, once the repository is public, GitHub's confirmation of where it was built.
Versions must go up: phones refuse an older one.

## Test builds

`./gradlew installDebug` installs "Hauspost" under a separate ID, next to a release.
It never touches the release's accounts or settings.

## Changing storage

Updates keep the database, so once a version is released, any change to the tables in
`core/src/store.rs` needs a migration from the previous `user_version`.
