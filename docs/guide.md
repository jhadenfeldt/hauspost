# Using Hauspost

## Adding an account

Type your address and Hauspost finds the servers for reading and sending. JMAP is preferred, so a
Stalwart server is used at its best.

- **Gmail:** you sign in on Google's own page in your browser, and Hauspost never sees your password. Google may
  say that it has not verified the app: choose "Advanced" to go on. You can take the access back at any time
  in your [Google account](https://myaccount.google.com/connections). An
  [app password](https://myaccount.google.com/apppasswords) works too. Everything else is known already. Archiving and deleting
  work as they do in Gmail, and it stores sent mail itself. Labels are folders here. "All Mail" must be visible to IMAP,
  as it is unless you changed that in Gmail's settings.
- **Yahoo** needs an [app password](https://login.yahoo.com/account/security) too, which Yahoo does
  not offer for every account. By default it shows apps only the newest messages of a large folder.
  Hauspost asks for all of them.
- **Other addresses:** Hauspost asks the domain itself. If it has no JMAP server and publishes no settings,
  two public services are asked: [Mozilla's list of mail providers](https://github.com/thunderbird/autoconfig),
  and Cloudflare's DNS for the servers that receive mail for the domain. They see the domain, but never
  your address. No lookup is made when you enter the server yourself.
- When a server no longer accepts your sign-in, open the account in the settings and choose **Sign in again**. Mail, drafts
  and settings stay. To go from an app password to signing in with Google, just add the same address again.
- Passwords are only sent over encrypted connections to servers with a valid certificate.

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

## Finding your way in a long list

As soon as you scroll, small marks appear at the right edge. Put a finger on them and slide up or down: days, months and years fan
out around it, and the list follows. In a folder this reaches as far as its mail is loaded.

## Snooze and send later

**Snooze** takes a mail out of the inbox until a time you choose. You find it in the open mail, in the preview (press and
hold a mail in the list), and as a swipe, if you choose that in **Settings > Inbox**. The mail comes back on top of the
inbox as new mail, or earlier if someone answers. Until then it is in the menu under **Snoozed**, where you can open it to
change the time or put it back.

Snoozing happens on your phone. The server does not know about it, so other mail apps still show the mail in the inbox.

To **send later**, tap the clock next to **Send**. The message waits in **Drafts** and shows when it goes out. Tap it to
change the time, send it now, or stop and edit it. Your phone sends it, so the phone has to be on and online at that time.
If it is not, the message goes out as soon as it is. If you change, send or delete the same draft in another mail app
before that, Hauspost does not send it and tells you.

## Invitations

A mail that invites you to something shows what, when and where above its text. **Yes**, **Maybe** and **No** send your answer to
the organizer right away, in the form that calendars such as Google's and Outlook's understand. You can change your mind, which sends
another answer.

**Add to calendar** opens your calendar app with everything filled in, and you save it there. Hauspost does not read your calendar,
so it cannot say whether you are free, and it does not change the event there when it is moved or cancelled.

## Unsubscribing

Newsletters and mailing lists that say how to leave them get an **Unsubscribe** button in the open mail.
It asks first. Then the app does what the sender offers: one request to their server, a message to their
address, or their web page in your browser. There is no button on mail that may be spam, because an answer would
only show that somebody reads it.

## When something goes wrong

**Settings > Log** shows what the app did: connections, commands, syncs, and what Android allowed.
It stays on the phone until you share it, and is there without having to turn anything on. It names
your mail servers and the phone model, but is made to hold no passwords, addresses or mail. Please
look through it before you add it to a public issue.

**Measure times** on the same page notes how long things take, and how many messages each account has. The
table at the end of the log shows it, with what took the most time altogether first. It is off until you turn it on.
