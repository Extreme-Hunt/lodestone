# Game updates before you press Play

Asked for on 1 January 2027. The last part of the third of five groups of ideas. The pictures of it were approved on the
same day.

## Why

Play first looks for a newer client, and downloads it when there is one. That is when somebody waits for it.

## What you get

- A switch in Settings, **General**: **Download game updates ahead of time**. It is on.
- Below it, the clients with how it goes: the newest version, a download with **Pause**, or **Install**; and **Check now**.
- On Home, below Play: "Newest version is ready".

It only updates what is there already. On a new computer nothing is downloaded until the first Play or Install. HDOS gets
its updates itself. RuneScape and RuneLite also get files of their own while they start; those aren't Lodestone's.

## How

- The worker that starts games also does this, when nothing happened for some seconds: three seconds after the start, and
  then every four hours, or after half an hour when there was no answer. A download that turns out to be no good isn't
  tried again by itself for a day: it would be downloaded for nothing each time. It is the same code as for Play, with the same
  checks. So there are never two that write the same files or settings.
- **The user comes first.** A download stops as soon as somebody presses Play for another client, signs in, or closes
  Lodestone. What was downloaded is thrown away: these downloads are at most some tens of MB, and the servers' answers are
  checked as a whole. It starts again when it is quiet. Play for the client that is being downloaded goes on with it.
- Nothing is looked for while a game is open that Lodestone started, unless the user asks for it.
- RuneLite is looked for at most once a day, as before. **Check now** always looks.
- What goes wrong is in the list and in Lodestone's log, not in a message: nobody asked for it.
- It works the same in the system tray.

## Order

1. A download that can be stopped
2. The worker
3. The switch, the list, and the line below Play
4. README, CHANGELOG, smoke test, review
