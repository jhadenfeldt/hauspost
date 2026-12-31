# Privacy

Last updated: December 30, 2026

Hauspost is an open source mail app for Android. It works on your phone and talks to your mail server directly. There is no
Hauspost server and no Hauspost account. The developer does not receive your mail, your addresses, your passwords or any
statistics about how you use the app. It contains no ads, no analytics and no crash reporting.

## What is stored on your phone

- **Your mail**, so that you can read and search it: messages, drafts, folders, and what you chose in the app, such as snoozed mail.
  Attachments you open are kept for about a week, so that they open again without the network.
- **Your sign-in.** Passwords and Google's access tokens are encrypted with a key that stays in the Android Keystore.
- **A log** of what the app did, for finding faults. It is limited in size. It names your mail servers and your phone model, but is made to hold
  no passwords, addresses or mail. It leaves the phone only when you share it.

All of this is in the app's private storage, which Android keeps from other apps. The mail database has no additional encryption of its
own, so it relies on Android's protection and your screen lock. Hauspost is left out of Android's backups.

## Who Hauspost talks to

- **Your mail servers**, over encrypted connections, to fetch, search, change and send mail. What you type in a search may be sent to
  them, to find mail that is not on the phone. Your mail provider has its own privacy policy.
- **Google**, only if you sign in with Google. See below.
- **While you add an account**, your mail domain is asked for its settings. If it has none, Mozilla's list of mail providers and Cloudflare's DNS
  are asked. They see the domain, never your full address. Nothing is looked up when you enter the server yourself.
- **Hugging Face**, only if you turn on Priority. The language model is downloaded from there once. It then runs on your phone, and no mail
  is sent anywhere for it.
- **What you ask for in a mail.** If you show images, open a link or unsubscribe, the sender's server or the site behind it is contacted. Images load only
  when you say so, or always for senders you choose. If you answer an invitation, the organizer gets your answer by mail.

Any server that is contacted sees your IP address, as with every connection on the internet.

## Signing in with Google

You sign in on Google's own page in your browser. Hauspost never sees your Google password. It asks for:

- **your email address**, to know which account you chose, and
- **access to your Gmail** (`https://mail.google.com/`), to read, sort, send and delete mail for you. Google offers no narrower
  permission for the mail protocols that Hauspost uses (IMAP and SMTP).

The tokens Google issues are stored encrypted on your phone and are sent only to Google. Your Gmail data goes only between your phone and Google,
except where you send it somewhere yourself, for example by forwarding a mail or sharing an attachment. The developer has no access to it. It is not
sold, not used for advertising, and not used to train general AI models. If you turn on Priority, the app learns on your phone, for you alone,
which of your mail matters to you.

Hauspost's use and transfer of information received from Google APIs to any other app will adhere to the
[Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements.

## Permissions

- **Contacts** are optional. If you allow them, names and pictures are read to show who wrote and to complete addresses. The contact list stays on
  your phone. An address you choose becomes part of the mail you send.
- **Notifications, alarms and running in the background** are for telling you about new mail, and for snoozing and sending at the time you chose.

Hauspost does not read your calendar or your location.

## Deleting your data

- **Remove an account** in the settings to delete its mail, drafts and sign-in from the phone. Nothing is deleted on the server.
- **Choices you made for a sender**, such as always showing images, stay until you uninstall Hauspost.
- **Turn off Priority** to delete the model and what it learned.
- **Uninstall Hauspost** to delete everything it stored on the phone.
- **Take back access at Google** at any time in your [Google account](https://myaccount.google.com/connections). Removing the account in Hauspost
  deletes the tokens from your phone, but does not end the permission at Google.

## If you write to us

Mail to the address below is received through Google Groups and read by the developer. It is used to answer you. What you write in a
[GitHub issue](https://github.com/jhadenfeldt/hauspost/issues) is public, so please look through a log before you add it there.

## Changes

If this changes, the new version appears here with a new date. Earlier versions are in the
[history of this file](https://github.com/jhadenfeldt/hauspost/commits/main/PRIVACY.md).

## Contact

[hauspost-support@googlegroups.com](mailto:hauspost-support@googlegroups.com)
