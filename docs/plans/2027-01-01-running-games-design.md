# Running games: stop, what happened, and folders

Asked for on 1 January 2027. First of five groups of ideas; each gets its own design. Approved on the same day.

## Why

When a game stops by itself, Lodestone says nothing unless that is within 10 seconds of the start. What the game printed
is thrown away. A game that hangs can only be ended outside Lodestone.

## What you get

### Running now

- Every game is one row: character, client, and a cross to stop it. A click on the row still brings the game to the front.
- The heading has the number of games. From two games on, it also has **Stop all**.
- Only the list scrolls when it doesn't fit, so Play stays where it is. When there is no room for three rows, the whole
  panel scrolls, as now.
- In Quick launch, **Stop** is beside "RuneLite running" below the name.

### Stop

- It always asks first, in the place of the row: "Stop RuneLite? Stonecutter stops playing at once." with **Keep playing**
  and **Stop game**.
- The game first gets the chance to close by itself. After 20 seconds it is ended. Until then the row says "Stopping…".
  (5 seconds at first. RuneLite itself takes up to 10 to save when its window closes. While the character is logged in it
  first asks the user, so after a second and a half Lodestone brings the game to the front and says to choose OK.)
- Only the game's own programs are ended, never a browser that was opened from it.
- A stopped game is never reported as a game that stopped by itself.

### When a game stops by itself

- A message: "RuneLite stopped by itself", with the character, how long after the start, and the cause when it is known.
  Buttons: **See what happened**, **Play again**, and close.
- Several at once become one message: "3 games stopped by themselves".
- It only appears when the game ended with an error, or when the log has a clear cause. When in doubt: no message, but
  the log is there.

### What happened

- A window with the last 10 starts on the left, and on the right what happened and the log, with **Only problems**,
  **Copy log** and **Open folder**.
- Known causes at first: out of memory, and no usable graphics card. Out of memory offers RuneLite's own options, where
  the memory is set. For everything else it says that Lodestone doesn't know why.
- Also opened with **Logs** in the settings of Old School and RuneScape.

### Folders

In the settings of each game: **Open folder** for screenshots and for logs. A button only appears when that folder exists.

## How

- **The log is a file that the game writes to itself**, not something that passes through Lodestone: games go on when
  Lodestone closes, and would otherwise fail on their next line. One file for each start, in `logs` in the
  settings folder, next to `log.txt`, readable only by the user.
- **Logins**: the session, character id and tokens of that start are replaced in everything that is shown or copied, and in
  the file itself when the game ends. Logs that were left behind are cleaned at the next start of Lodestone; for that it
  looks for the shape of a login, because it no longer knows the login itself.
- **Size**: the files are appended to. One that gets larger than 10 MB is emptied while Lodestone is open. The oldest go
  when there are more than 10.
- **No setting** for the log or the message. They cost next to nothing and are needed when something already went wrong.
- `Running` also hands out a `Stop`, as it does a `Front`. macOS and Linux: a signal to the game's programs in the process
  group. Windows: a request to close to its windows, then the end of its programs in the job.
- RuneScape on macOS: the helper must go on until the game has ended, and its held launcher can't react to a signal until
  it goes on.
- How a game ended: the exit code of the program that was started. RuneLite's launcher ends well before the game does, so
  there only the log can tell.

## Not part of this

- Games that were started before Lodestone was opened stay out of the list, as now.
- No live log while playing; the window shows what there is when it opens.
- Nothing is sent anywhere.

## To find out first

1. Which exit code every client gives when it is closed normally, on each system. A client that gives an error then is left
   out of the message, or its code is.
2. Where RuneScape and the official Old School client keep screenshots and logs on each system. On macOS, RuneScape has a
   home folder for each character.
3. Whether a game prints its login. If one does, its output isn't kept.

What can't be tried here (Windows, Linux) goes in the smoke test, and the message stays off for a client on a system until
its normal end is known.

### Found

- **RuneLite's output**: on Windows and Linux its launcher hands it on, so it lands in the file. On macOS the launcher starts
  the game without that. There, what RuneLite added to its own `.runelite/logs/client.log` since the start is added to the
  file when the game ends. Several RuneLites share that file, so lines of another character can be in it.
- **RuneLite's crashes**: Java writes a report to `.runelite/logs/jvm_crash_pid_….log` on every system. The first lines say
  whether the memory was full or the graphics driver failed. This is the clear cause for RuneLite.
- **RuneLite's settings** are saved when its window closes, and else every 5 minutes. So Stop asks the window to close. On
  Linux no program can do that; there a change of the last minutes can get lost.
- **Exit codes**: a program that the system ended for a fault (a signal such as SIGSEGV, or an exception code on Windows)
  never ended normally. That counts for the Java clients. Jagex's own clients may do so on a normal end, so for those only an
  error in the first 10 seconds counts, as before, until they were tried.
- **Jagex's clients** print nearly nothing. On macOS both say "Failed to init CGL context" without a usable graphics card.
- **Folders**: only those of RuneLite are known for sure.

## Left as it is

- When Lodestone closes within twenty seconds after Stop, a game that hangs goes on. Ending it at once would also end a
  RuneLite that is still saving.
- A RuneLite on a Mac that went on after Lodestone closed: its log here has only what its launcher said. The rest is in
  RuneLite's own logs, together with that of all other characters.

## Found later: a quick launcher on Windows

A program was tied to the job after it had started. A quick one could start the next program before that, which Lodestone
then lost: Stop didn't end it, and it was gone from Running now. Now a program starts paused and only goes on once it is tied.

## First of all: the window tests on Windows

Twice, a test run on Windows ended with exit code 2173 and no failed test. That is probably a message of the debug layer of
Direct3D, which only builds for tests switch on. The window tests get a renderer without that layer. Then the same run is
repeated several times.

The result: with the layer 1 of 15 runs ended with 2173, without it 0 of 19. That fits the cause, but is too few to prove
it. When 2173 comes back, the cause is something else.

## Order

1. The window tests on Windows
2. The log file, its cleaning and its limits
3. Stop, in both views, and the list that scrolls
4. The message and What happened
5. Folders
6. README, CHANGELOG, smoke test, review
