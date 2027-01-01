# Breather

Breather is a macOS menu bar app that reminds you to take breaks. It is
written in Rust and uses the standard AppKit controls.

- Any number of breaks with their own length, schedule, days and hours, also
  timed by calendar events.
- Rules that skip, postpone or rest a break while something is going on.
- A break screen with a countdown on every display, with optional Postpone,
  Skip and End Break buttons and limits on them.
- Time away from the keyboard, sleep, screen sleep and a locked screen count
  as rest.
- Actions around a break: sounds, volume, speech, notifications, screen
  flash, scripts and shortcuts.
- Global keyboard shortcuts and `breather://` URLs.
- English, Vietnamese and Simplified Chinese.
- No network access, no analytics.

It needs macOS 26 or later.

## Install

1. Install the Xcode command line tools:

   ```sh
   xcode-select --install
   ```

2. Install Rust with [rustup](https://rustup.rs):

   ```sh
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

3. In the folder of this repository, build and install the app:

   ```sh
   cargo xtask install
   ```

This builds a release, signs it ad hoc and puts `Breather.app` in
`/Applications`. Open it from there. To update, run the same command again,
then quit Breather and open it again. Your settings are kept.

## Rules

The Rules page of Settings holds rules that act when a break comes due. A
rule has a condition, what to do while it holds, and the breaks it applies
to: every break or chosen ones.

| Condition | Holds while |
|---|---|
| An app is in front | The chosen app is the one in use. |
| An app is running | The chosen app is open, also one that only has a menu bar item. |
| An app is full screen | An app fills a screen in full screen mode or with a borderless window. |
| The screen saver is on | The screen saver runs. Breather learns of it when it starts, so one already running when Breather opens is not seen. |
| A calendar event | A matching event is going on. |
| A script succeeds | The script exits with 0. |

| Then | What happens to a break that comes due |
|---|---|
| Skip the break | This one is passed over. |
| Postpone the break | It moves on by the set minutes, and again if the rule still holds then. |
| Count as a rest | The time counts as a rest, as the break's "Natural breaks" choice says. A break that ignores natural rests is not affected. A one-time or calendar break waits until the condition ends. |

When several rules hold, the upper one wins. Skipping and postponing by rule
use none of your limits and run no actions. A break you start yourself is
never held back, and a break already on screen is not stopped by a rule. The
menu says why the next break is held.

A rule's script is a `.sh`, `.scpt`, `.applescript` or executable file. It
has these limits:

- It runs only when a break it applies to is due. With "Count as a rest" it
  is asked again every minute while it keeps succeeding.
- It has 5 seconds. One that takes longer, fails or cannot be run does not
  match, and the break waits no longer than that. Settings shows why a script
  could not be run.
- It gets `BREATHER_EVENT=rule` and no break name, as one answer serves every
  break.
- It is stopped when Breather quits.

## Calendar

A break can be timed "By calendar events", due when a matching event starts
or ends, and a rule can hold during one. Choose the calendars, or none for
all of them, and keywords separated by commas. An event matches when its
title, location, notes or URL holds one of them, in any case; without
keywords every event matches. All-day events, canceled events and invitations
you declined are left out. Breather looks 48 hours ahead and follows changes
to the events. A start or end that passes while the Mac sleeps or is locked
is not made up later.

macOS asks for full access to your calendars when you first choose such a
condition or schedule, never when Breather starts. Without access Breather
runs as usual, no event matches, and Settings says why, with a button to
System Settings (Privacy & Security, Calendars). Breather only reads the
events and writes nothing of them to a file or a log. The settings file holds
your keywords and the identifiers of the chosen calendars.

## How a break starts and ends

Each break chooses on its page how it starts when due:

- **Right away**, the default.
- **Wait until you pause**: after 15 seconds without input, and after 60
  seconds at the latest.
- **Ask first**: a small panel offers Start, Postpone and Skip, and the break
  starts by itself after the set seconds. The panel never takes the keyboard.
  Postpone and Skip count against your limits.

A break you start yourself starts at once. Further choices, all off at first:

- Keep the break screen after the time is up, until you press End Break.
  Cmd+Q still quits.
- Show how often the break was completed, postponed and skipped today. A
  break is completed when it had its full time. The counts start over when
  Breather restarts.
- Skip the break when one above it in the list is due within some minutes.
- Count the break again after one above it ends. This is for breaks that
  repeat at a fixed or random interval.

## Actions

Each break has its own list of actions under "Actions" on its page. An
action runs at one of these moments: a number of seconds before the start,
at the start, at the end (also when ended early), when postponed, or when
skipped. "Try" runs it at once. The last failure of an action is shown under
it until it runs without one.

| Action | What it does |
|---|---|
| Play a sound | A system sound or a file, at its own volume. Before or during a break it can repeat until the break is over. |
| Stop or fade sounds | Stops the sounds Breather is playing, fading over the given seconds. |
| Set the volume | Sets the volume of the current sound output and remembers the old one. |
| Restore the volume | Puts back the remembered volume of each output. |
| Speak a sentence | Reads the text aloud; `{break}` stands for the break's name. |
| Show a notification | A macOS notification. macOS asks for permission when you add or try one. |
| Flash the screen | Three soft pulses on every screen. |
| Run a script | A `.sh`, `.scpt`, `.applescript` or executable file. |
| Run a shortcut | A shortcut of the Shortcuts app, by name. |

Scripts and shortcuts run beside Breather and are stopped after 60 seconds,
or when Breather quits. What a script leaves running in the background after
it ended is left alone.
They get the break's name in `BREATHER_BREAK` and the moment in
`BREATHER_EVENT` (`before_start`, `start`, `end`, `postponed` or
`skipped`). An action that fails never delays or stops a break.

## Keyboard shortcuts

Under General, set shortcuts for starting the next break, postponing,
skipping, and pausing or resuming. None is set at first. A shortcut needs
Command, Option or Control, or a function key. No Accessibility permission
is needed. While a break is shown, Postpone and Skip act like its buttons.

## URLs

Other apps and scripts can control Breather, for example with
`open "breather://pause?minutes=30"`.

| URL | What it does |
|---|---|
| `breather://start` | Starts the next break. |
| `breather://start?break=Micro` | Starts the enabled break of that name. Encode spaces and other special characters with `%XX`. |
| `breather://postpone` | Postpones the shown or the next break. |
| `breather://skip` | Skips the shown or the next break. |
| `breather://pause` | Pauses until resumed. |
| `breather://pause?minutes=30` | Pauses for 1 to 10080 minutes. |
| `breather://resume` | Resumes. |
| `breather://reset` | Counts every break again from now. |
| `breather://settings` | Opens Settings. |

Postpone and skip keep their limits. Unknown URLs and parameters are
ignored. A URL cannot add actions or change settings, but the actions you
set up run as they would for the same command from the menu.

## Settings and data

The configuration is stored in
`~/Library/Application Support/Breather/config.json`, with a copy in
`config.json.bak`. If the file is damaged, Breather keeps it under another
name, loads the copy and tells you. A configuration of an older version is
upgraded with every value kept.

To remove Breather, switch off "Open at login" in Settings, quit the app, and
delete `/Applications/Breather.app` and the folder above.

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask bundle   # target/release/Breather.app, without installing
```

`crates/breather-core` holds the break rules, the configuration file and the
texts, and does not depend on macOS. `crates/breather-app` is the AppKit app.

## License

[MIT](LICENSE)
