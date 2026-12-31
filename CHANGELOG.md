# What's new

## 0.21.0

**Sign in with Google.** Gmail no longer needs an app password. You sign in on Google's own page in your browser, and Hauspost
never sees your password.

- You already use Gmail here with an app password? It keeps working. To change over, add the same address again. Your mail and settings stay.
- Google may say that it has not verified the app. That is true: Hauspost is open source, but Google has not checked it yet. Choose "Advanced" to go on.
- **Sign in again.** When a server no longer accepts your sign-in, the account's page now has a button for it. You no longer have to add the account again.
- **A privacy policy.** What stays on your phone, and who Hauspost talks to, is now [written down](https://github.com/jhadenfeldt/hauspost/blob/main/PRIVACY.md).

## 0.20.0

**A new look.** The same Hauspost, drawn with more care.

- What is new lies on a raised sheet, and mail you have read stays quietly below it. An open mail is a sheet of its own.
- A new typeface, Geist, with clearer steps between sender, subject and the rest. Numbers and times line up.
- Your accounts now have the strongest colors on the screen. The only filled buttons are the ones for writing.
- **A mail opens out of its row**, and goes back to where it is by then. If animations are off on your phone, this one is too.
- Updates and Promotions say who wrote, before you open them.
- When there is nothing new, the inbox says so, and when it last checked.
- Lists show the day, such as "Tue", for the past week. An open mail shows its full date and time.
- All eight themes have the new layers, in light, dark and black.

## 0.19.1

- The menu and back buttons, the account tabs and the mail below them now start on one line at the left.

## 0.19.0

**Fast scroll.** Scroll a little, and small marks appear at the right edge of the inbox. Slide your finger along them: the days,
months and years fan out around it, and the list goes there with you, back to your oldest mail. It works in folders too, for the
mail that is loaded.

## 0.18.1

- Switching between Priority and Other now always starts at the top of the list. Coming back from a mail still keeps your place.

## 0.18.0

**Answer invitations.** A mail that invites you to something now shows what, when and where above its text, in your own time zone.

- **Yes**, **Maybe** and **No** tell the organizer, in the form that calendars understand. You can change your mind later.
- **Add to calendar** opens your calendar app with everything filled in. Hauspost needs no access to your calendar for this.
- When an event is cancelled or changed, or somebody answers yours, the mail says so at the top. Once you have opened that mail,
  the old invitation can no longer be answered by mistake.
- Nothing of this is shown for mail that may be spam.

## 0.17.1

**Check where your download was built.** Hauspost's repository is now public, and from this version on, GitHub confirms that each
download was built there from the published source code. The [readme](https://github.com/jhadenfeldt/hauspost#check-your-download) shows how to check it.

The app itself is the same as 0.17.0.

## 0.17.0

**Formatted text.** Write in bold, italic or underlined, make lists, and turn words into links. The buttons are above the keyboard while
you write. Lists go on by themselves with every new line, and an empty point ends them.

**Forward and answer with the layout.** A newsletter, an invoice or any other designed mail now keeps its layout when you forward it
or answer it. Until now, only its text went along.

### Also new
- Drafts keep their formatting on all your devices, and drafts from other apps keep theirs in Hauspost. If one has more than
  Hauspost can show, such as colors, you see a note before you change it.

### Good to know
- Messages without formatting still go out as plain text. Formatted ones also carry a plain text version, for mail apps that show no
  formatting.
- Pictures inside a mail that are part of it, and not loaded from the web, are not forwarded yet. Their description takes their place.

## 0.16.3

**Account tabs everywhere.** **Sent**, **Archive**, **Trash**, **Spam**, **Updates** and **Promotions** now have the account tabs at the
top too, as in the inbox.

**A tidier mail view.** The buttons above a mail are now in one row: **Show images** and **Unsubscribe**. The dark background, and
always showing images from a sender, are in the new menu next to the time.

## 0.16.2

**Drafts by account.** If you have more than one account, each draft now shows the account it belongs to. The account tabs from
the inbox are at the top of **Drafts** and **Snoozed** too, and as in the inbox, press and hold to combine accounts.

### Also new
- The list of drafts shows recipients by name, without the address behind it.

## 0.16.1

**Choose a time on a clock.** When you pick your own time for Snooze or Send later, you now get a clock face. Tap the keyboard
to type the time instead.

## 0.16.0

**Snooze.** Put a mail off until later today, tomorrow, Monday, or any day and time. It leaves the inbox and comes back on
top, with a notification. If someone answers before that, it comes back right away. You find **Snooze** in the open mail
and in the preview, and you can put it on a swipe in **Settings > Inbox**.

**Send later.** Tap the clock next to **Send** and choose when the message goes out. Until then it waits in **Drafts**,
where you can change the time, send it now, or stop it.

**Open source.** Hauspost is now free software under the GPL-3.0 license.

### Also new
- A notification tells you if a message could not be sent while the app was closed.

### Good to know
- Your phone does the snoozing. In other mail apps, a snoozed mail stays in the inbox.
- Your phone also sends the scheduled messages, so it has to be on and online at that time. If it is not, the message goes
  out as soon as it is.
- Hauspost now uses Android's permission for exact alarms, to be on time. Android does not ask you about it.

## 0.15.0

**A calmer start.** Hauspost now opens with its own little moment: the roof settles on the house, and your inbox appears.
It takes about half a second and uses the colors of your theme.

**A tidier menu.** Accounts and folders in the menu start collapsed. Open the ones you use, and they stay open.

### Also new
- There is no animation when you tap a notification or share something to Hauspost, or if you turned off animations in Android.
- The animation needs Android 12 or newer. Android 10 and 11 go straight to the inbox.

## 0.14.0

**Drafts everywhere.** Drafts are kept on your mail server, so you can start on the phone and finish in another mail app, or the other way round.

**Search by sender.** Type `from:` in the search, or tap **From…**, and choose from the people who wrote to you.

Notes for earlier versions were not kept.
