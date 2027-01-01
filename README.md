# Breather

Breather is a macOS menu bar app that reminds you to take breaks. It is
written in Rust and uses the standard AppKit controls.

- Any number of breaks with their own length, schedule, days and hours.
- A break screen with a countdown on every display, with optional Postpone,
  Skip and End Break buttons and limits on them.
- Time away from the keyboard, sleep, screen sleep and a locked screen count\n  as rest.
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
name, loads the copy and tells you.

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
