# Hauspost

**All your mail in one quiet inbox, on your phone and nobody else's.**

Hauspost is an open source mail app for Android. It puts all your accounts into one inbox, sorts out what matters on the phone
itself, and talks to your mail server directly. No account with us, no ads, no tracking, and no Google services needed.

[<img src="docs/obtainium.png" height="48" alt="Add to Obtainium">](https://apps.obtainium.imranr.dev/redirect?r=obtainium://app/%7B%22id%22%3A%22dev.hadenfeldt.hauspost%22%2C%22url%22%3A%22https%3A%2F%2Fgithub.com%2Fjhadenfeldt%2Fhauspost%22%2C%22author%22%3A%22jhadenfeldt%22%2C%22name%22%3A%22Hauspost%22%7D)

[**Website**](https://hauspost.hadenfeldt.dev) · [**Download the APK**](https://github.com/jhadenfeldt/hauspost/releases/latest) · [Install with Obtainium](#install) · [Check your download](#check-your-download) · [What's new](CHANGELOG.md)

| | | | |
| :-: | :-: | :-: | :-: |
| <img src="docs/screens/inbox.png" width="200" alt="The inbox, with Priority and Other, and mail of three accounts"> | <img src="docs/screens/mail.png" width="200" alt="An open mail"> | <img src="docs/screens/search.png" width="200" alt="Search results from three accounts"> | <img src="docs/screens/themes.png" width="200" alt="Choosing a theme"> |

## Why you might like it

- **One inbox for everything.** Each account has a color, so you always see where mail came from. Tap one to see only
  that account, or touch and hold to combine a few.
- **What matters comes first.** Receipts, notices and promotions are kept apart. If you like, a small language model
  splits the inbox into Priority and Other. It runs on your phone, so no mail leaves it.
- **At home with your own server.** Built for [Stalwart](https://stalw.art) and other JMAP servers. Gmail, Yahoo and other IMAP
  servers work too. Type your address, and Hauspost finds the settings.
- **New mail at once, without Google.** Notifications come straight from your server.
- **Finds old mail.** Search looks through all accounts, on the phone and on the server. Type `from:` and it completes
  the sender.
- **Private by default.** Images in mail load only when you say so, or always for senders you choose. Newsletters get
  an Unsubscribe button. Your contacts stay on the phone.
- **Feels like yours.** Eight themes, including the colors of your wallpaper and pure black. Swipes do what you choose.

And what you expect from a mail app: attachments, folders, formatted text, calendar invitations, forwarding, signatures, snooze, send
later, undo, spam reports, drafts that are kept on the server, and sharing from other apps.

## Install

You need Android 10 or newer.

**With [Obtainium](https://obtainium.imranr.dev)**, which also brings you updates: tap the button at the top of this page on your phone.
It opens a page of the Obtainium project, which hands Hauspost over to the app. Or choose **Add App** in Obtainium, enter this
address and tap **Add**.

```
https://github.com/jhadenfeldt/hauspost
```

**By hand:** download the `.apk` from the [latest release](https://github.com/jhadenfeldt/hauspost/releases/latest) and open it.
Android asks once whether your browser may install apps. To update, install the newer APK over the old one. Your accounts
and settings stay.

Then add your account. With Gmail you sign in on Google's page, and Yahoo needs an app password: [here is how](docs/guide.md#adding-an-account).

## Check your download

You don't have to take our word for what you install.

**The signature.** Every release is signed with the same key, and Android refuses updates signed with another one. To check your
first install, compare the certificate, for example with [AppVerifier](https://github.com/soupslurpr/AppVerifier) on the phone:

```
dev.hadenfeldt.hauspost
C8:2C:23:95:E7:84:83:2E:FB:A0:E4:34:D5:74:B3:57:7D:AD:80:08:8C:0C:31:07:9C:A9:BF:34:1B:26:F0:11
```

or on a computer with Android's build tools:

```sh
apksigner verify --print-certs hauspost-*.apk
```

**The file.** Each release has a `.sha256` file. With both in one folder:

```sh
sha256sum -c hauspost-*.apk.sha256
```

**Where it was built.** Releases are built by [GitHub Actions](.github/workflows/release.yml) from the code in this repository, never on
somebody's computer. GitHub confirms that for releases made since the repository became public:

```sh
gh attestation verify hauspost-*.apk --repo jhadenfeldt/hauspost
```

## Who Hauspost talks to

Your mail servers. Apart from them:

- While you add an account, your mail domain is asked for its settings. If it has none, Mozilla's list of mail providers and Cloudflare's DNS are
  asked. They see the domain, never your address. You can also enter the server yourself.
- If you turn on Priority, the language model is downloaded once from Hugging Face.
- If you sign in with Google, Google's sign-in page, in your browser.
- What you ask for in a mail: its images, its links, or leaving a newsletter.

What is stored, and what Google sign-in is used for, is in the [privacy policy](PRIVACY.md).

## Good to know

Hauspost is young and changes often. Not there yet:
Exchange. A Mac app that shares the same mail engine is planned.

Something wrong? **Settings > Log** shows what the app did, without passwords, addresses or mail. Look through it,
then add it to an [issue](https://github.com/jhadenfeldt/hauspost/issues).

## More

- [Using Hauspost](docs/guide.md): accounts, Priority and Other, the log
- [Working on Hauspost](docs/building.md): how the code is laid out, building it, a test server
- [Releasing](docs/releasing.md)

## License

Hauspost is free software under the [GNU General Public License, version 3](LICENSE). You may use, study, change and
share it. If you distribute it, changed or not, pass on the source code under the same license. It comes without any warranty.

The language model for Priority is not part of the app and has [its own license](docs/guide.md#priority-and-other) (MIT).
The typeface is [Geist](https://github.com/vercel/geist-font), under the [SIL Open Font License](android/app/src/main/assets/geist-license.txt).
