# Breather

Breather is a macOS menu bar app that reminds you to take breaks. It is
written in Rust and uses the standard AppKit controls.

- Any number of breaks with their own length, schedule, days and hours, also
  timed by calendar events.
- Rules that skip, postpone or rest a break while something is going on.
- A break screen with a countdown and its progress on every display, with
  optional Postpone, Skip and End Break buttons and limits on them.
- Time away from the keyboard, sleep, screen sleep and a locked screen count
  as rest.
- Themes behind a break: text, pictures, pages on your Mac or on the web.
- A log of your breaks with statistics, and optionally the time in each app.
- Actions around a break: sounds, volume, speech, notifications, screen
  flash, scripts and shortcuts.
- Global keyboard shortcuts, `breather://` URLs and actions for the Shortcuts
  app.
- A Focus filter that your rules can follow.
- A menu bar item that shows as much as you choose.
- English, Vietnamese and Simplified Chinese.
- No analytics. Nothing uses the network except a web theme that you add.

It needs macOS 26 or later.

## Install

Open Terminal (press Command+Space, type `Terminal`, press Return), paste this
line and press Return:

```sh
curl -fsSL https://github.com/hungnb94/breather/releases/latest/download/install.sh | sh
```

It downloads the latest [release](https://github.com/hungnb94/breather/releases),
puts `Breather.app` in `/Applications` and opens it. Nothing else has to be
installed first. It works on Macs with Apple silicon and with Intel.

To update, run the same line again. It quits Breather, replaces it and opens the
new version. Your settings are kept. macOS may ask again for permissions you
gave, such as the one for your calendars.

### Without Terminal

Breather is not registered with Apple, so macOS blocks a copy that you download
with a browser until you allow it. You do this again for every update.

1. Download [Breather.dmg](https://github.com/hungnb94/breather/releases/latest/download/Breather.dmg),
   open it and drag Breather to Applications. To update, quit Breather first and
   replace the old app.
2. Open Breather from Applications. macOS says that it cannot check the app.
   Click Done.
3. Open System Settings, Privacy & Security, scroll down to Security, and click
   Open Anyway next to Breather. Confirm with your password.

### The first time

On its first run Breather opens an assistant: choose the language, whether to
open at login, and the breaks to start with. Each of the two cards, Normal (10
minutes every 60 minutes) and Micro (15 seconds every 15 minutes), is chosen
on its own, so you can take both, one or none. Closing it without Done keeps
both. "Setup Assistant…" under General opens it again; it
then only adds the breaks you choose and changes none that are there.

## Settings

The sidebar of Settings lists your breaks, each with its schedule, above the
other pages. Drag a break to move it. To add, copy, move or delete one, use
the "+" and "⋯" buttons, right-click it, or use the keyboard:

| Keys | What they do |
|---|---|
| Command+N | Adds a break. |
| Command+D | Copies the chosen break. |
| Option+Command+Up or Down | Moves the chosen break. |
| Delete | Deletes the chosen break, after asking. The list has to have the keyboard. |
| Command+, | Opens Settings, from any window of Breather. |
| Command+W | Closes the window. |
| Command+Q | Quits Breather. |

The Simple and Expert switch in the toolbar applies to the whole window and is
remembered. It changes no setting of a break.

- **Simple** has one page for a break: its name, on or off, length, repeats,
  days and hours, background, themes, and whether it offers Postpone and Skip.
  It says how many of the options it hides are changed, with a button to
  Expert. A new installation starts here.
- **Expert** has every option on the tabs Schedule, Look, Controls and
  Actions, with the rare ones under "Advanced". After an update Breather
  starts here if your settings use an option that Simple hides.

## Menu bar

The menu of the menu bar item starts, postpones, skips, pauses and resets
breaks, and opens Settings. It also lists each break that is paused by itself,
to resume it. Under General choose:

- Whether the item is shown at all. Without it and without the Dock icon, open
  Breather again from the Finder to get to Settings.
- Whether it has an icon, and next to it nothing, the time left, or the name
  and the time left. The icon comes back while there is no time to show, as
  during a pause.
- Whether only breaks of 1 minute or longer count for it.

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
| A Focus with Breather is on | A Focus is on whose Breather filter is switched on. |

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

### Focus

To let a rule follow a Focus, open System Settings, Focus, pick one, and under
Focus Filters add Breather and switch on "Apply the rules for a Focus", which is
off at first. The condition "A Focus with Breather is on" then holds while that
Focus is on. No permission is needed. The filter is in every release. If you build
Breather yourself, it needs Xcode, as described under Development.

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
  break is completed when it had its full time. The counts, and the postpones
  and skips used against your limits, are kept when Breather restarts.
- Skip the break when one above it in the list is due within some minutes.
- Count the break again after one above it ends. This is for breaks that
  repeat at a fixed or random interval.

## Themes

A theme is what a break screen shows behind the countdown and the buttons.
Choose one or more on the page of each break; several take turns, in order or
at random. A break shows Simple, the plain background, unless you choose
otherwise.

The background is one of six built-in gradients, one of six built-in colors or
a color of your own, a blur of the screen, or a new random color for each
break. New breaks and Normal start with a gradient, Micro with the blur.

The page of a break shows a small preview of its background and first theme.
For an HTML or web page it shows only an icon and the name, so that Settings
never uses the network. "Preview on Full Screen" shows the break as it will
look, until you click or press Esc.

| Theme | What it shows |
|---|---|
| Simple | The background alone. |
| Clock | A clock with hands. |
| Breathing | A circle that grows for 4 seconds and shrinks for 6. With Reduce Motion it only fades. |
| Reminders | One short sentence each break, in your language. |

The Themes page of Settings also makes your own:

| Theme | What it shows |
|---|---|
| Text | One of your sentences each break. |
| Pictures | One of your pictures each break, whole or filling the screen. |
| HTML page | A `.html` file, copied alone, or a folder with `index.html`, copied whole. It cannot use the network or read other files. |
| Web page | An `https` address. |

Pictures and pages are copied into Breather's folder, so moving the originals
changes nothing. One copy takes at most 200 MB and 2000 files, and links are
not followed. To save memory a picture is shown with one pixel per point, which
is a little softer than a Retina screen could show it. Preview shows a theme on the screen in use until you click or
press Esc. A deleted theme goes to the Trash, and breaks that used it show
Simple. So does a theme that cannot be shown, such as a missing file or a web
page that has not loaded within 5 seconds; the break is not delayed.

### Network use

A web theme is the only thing in Breather that uses the network, and only
while it is shown in a break or a preview. The page is loaded anew each time,
and its cookies are not kept. Only `https` is followed. It cannot open
windows, download files or use the camera, the microphone or your location,
and it takes no clicks or keys. What the site itself records about a visit is
up to the site.

## Activity

The log records for each break its name, when it started, how long it was on
screen and how it ended: completed, ended early, postponed, skipped, skipped
by a rule, or replaced by a natural break. A break that a rule postpones is
not recorded. Logging is on at first and can be switched off on the Activity
page. Entries older than 365 days are deleted.

The Activity page lists the log, for all days or one, and shows for the last
7 or 30 days what you completed, postponed and skipped, with the completion
rate: completed breaks out of those completed, ended early or skipped. Export
CSV saves the log of breaks. Delete All removes the log and the app time;
today's postpone and skip counts stay.

"Count the time in each app" is off at first. Switched on, it keeps the name,
the bundle identifier and the total per day of the app in front, never window
titles. Time while you are away, on a break, or more than 5 minutes without
input is not counted. The apps used longest are listed on the Activity page.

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

## Global shortcuts

Under General, set shortcuts for starting the next break, postponing,
skipping, and pausing or resuming. None is set at first. A shortcut needs
Command, Option or Control, or a function key. No Accessibility permission
is needed. While a break is shown, Postpone and Skip act like its buttons.

## Actions for the Shortcuts app

The Shortcuts app lists these actions under Breather. If you build Breather
yourself, they need Xcode, as described under Development.

| Action | What it does |
|---|---|
| Start Break | Starts the chosen break, or the next one. |
| Postpone Break | Postpones the break on screen, or else the next one, by the given minutes. |
| Skip Break | Skips the break on screen. |
| Pause Breaks | Pauses one break or all, for the given minutes or until resumed. |
| Resume Breaks | Resumes one break or all. |
| Reset Breaks | Counts one break or all again from now. |
| Set When Break Is Due | Makes a break due after the given minutes, for once also outside its days and hours. |
| Get Break Status | Gives the name of a break, whether it is switched on, paused or on screen, and when it is due. |

Minutes go from 1 to 10080. A shortcut remembers the break itself, so renaming
it does no harm. The limits on postponing and skipping and the locked buttons
hold here too. When an action cannot be done, Shortcuts shows the reason. If
Breather is not running, macOS starts it in the background, and no window
opens.

While one break is paused the others go on. Quitting Breather ends a pause.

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
upgraded with every value kept. The size and place of the Settings window are
not in this file. macOS keeps them in the preferences of the app,
`~/Library/Preferences/io.github.hungnb94.breather.plist`.

The other files are in the same folder and stay on your Mac:

| File or folder | What it holds |
|---|---|
| `usage.json` | Today's counts and whose turn it is among a break's themes. |
| `themes/` | Your themes, with the copies of their pictures and pages. |
| `activity/` | The log of breaks and the app time, one file per month. |
| `web-rules/` | The rules that keep web pages off the network or on `https`, as macOS compiled them. |

To remove Breather, switch off "Open at login" in Settings, quit the app, and
delete `/Applications/Breather.app`, the folder above and the preferences
file.

## Development

To build Breather, install the Xcode command line tools with
`xcode-select --install` and Rust with [rustup](https://rustup.rs). Then run this
in the folder of this repository:

```sh
cargo xtask install
```

It builds a release, signs it ad hoc and puts `Breather.app` in `/Applications`.
An app you built yourself opens without the steps in System Settings. If Breather
is running, quit it and open it again.

The command line tools are enough for everything except the actions for
Shortcuts and the Focus filter. For those, install Xcode from the App Store,
open it once, select it, and then build:

```sh
sudo xcode-select --switch /Applications/Xcode.app
```

Without Xcode the build says that they are missing, and the rest of the app
works.

The other commands:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask bundle   # target/release/Breather.app, without installing
cargo xtask dmg      # target/universal/Breather.dmg, for every Mac; needs Xcode
```

`cargo xtask dmg` also needs both Rust targets:
`rustup target add aarch64-apple-darwin x86_64-apple-darwin`.

`crates/breather-core` holds the break rules, the configuration file and the
texts, and does not depend on macOS. `crates/breather-app` is the AppKit app.
`shortcuts` is the Swift code for Shortcuts and the Focus filter. Only
`cargo xtask` compiles it, so the other commands need no Swift.

### Releases

Every merge into `main` publishes a release, so every pull request sets the next
version in `Cargo.toml`. Run `cargo check` afterwards and commit `Cargo.lock` too.
The title of the pull request decides which version is next:

| Title | Next version after 0.2.0 |
|---|---|
| `feat: …` | 0.3.0 |
| `feat!: …`, or `!` after any other type: a breaking change | 0.3.0 or 1.0.0. From 1.0.0 on, the next major version. |
| `fix: …`, `docs: …`, `ci: …` and the other types | 0.2.1 |

If another pull request is merged first, update your branch and set the version
again.

## License

[MIT](LICENSE)
