# Install

Oxidive needs macOS 14 or later on a Mac with Apple silicon.

## Download

1. Download the latest `Oxidive-<version>.dmg` from the [releases page](https://github.com/nhtera/oxidive/releases/latest).
2. Open it and drag **Oxidive** to **Applications**.
3. Open Oxidive from Applications. It lives in the menu bar.

The app is signed and notarized by Apple, and updates itself from the same releases page (see [Troubleshooting](troubleshooting.md#updates)).

## Homebrew

```sh
brew tap nhtera/oxidive https://github.com/nhtera/oxidive
brew trust nhtera/oxidive
brew install --cask oxidive
```

## The setup window

On first launch a setup window walks you through three steps. It takes about a minute, and you can open it again from the menu with **Set Up Oxidive…**.

1. **Permissions.** Allow **Accessibility** and **Screen Recording**. For voice, also allow **Microphone** and **Speech Recognition**. Each row turns green by itself. If Screen Recording asks for it, press **Reopen Oxidive**.
2. **A planner.** Get a free Gemini API key at [aistudio.google.com/apikey](https://aistudio.google.com/apikey), paste it and press **Check and save**. Oxidive checks it with Google and keeps it in your Keychain. No key? You can plan with the Claude Code or Codex already signed in on your Mac instead, see [Planners](planners.md).
3. **Checks.** Press **Run checks**, then **Try: open Calculator**.

Then go on to [your first task](first-task.md).

## Build from source

You need Rust and the Xcode command line tools.

```sh
git clone https://github.com/nhtera/oxidive && cd oxidive
cargo test
./scripts/bundle.sh          # dist/Oxidive.app
```

[Development](DEVELOPMENT.md) has the architecture, the test scripts and the development switches.
