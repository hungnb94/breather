# Breather

Breather is a macOS menu bar app that reminds you to take breaks. It is
written in Rust and uses the standard AppKit controls.

- Any number of breaks with their own length, schedule, days and hours.
- A break screen with a countdown on every display, with optional Postpone,
  Skip and End Break buttons and limits on them.
- Time away from the keyboard, sleep and screen sleep count as rest.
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
