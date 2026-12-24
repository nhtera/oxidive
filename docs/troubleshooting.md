# Troubleshooting

## Permissions

Oxidive needs Accessibility and Screen Recording, and for voice, Microphone and Speech Recognition. Open **Set Up Oxidive…** from the menu to see each one and allow it. After a change to Screen Recording, macOS needs Oxidive to reopen: press **Reopen Oxidive**.

## Voice does not start

Oxidive says why instead of staying silent: microphone access off (it opens the right System Settings page), no microphone (Mac mini, Mac Studio), an input that will not start, or no API key yet. A hold with only silence or noise ends with "I didn't hear a task". Bluetooth microphones can take a few seconds the first time; see [Voice](voice.md#microphones).

## Logs and diagnostics

- Logs are in `~/Library/Logs/Oxidive` (`app.log`, `core.log`, cut at 2 MB), with a backtrace in `core-panic.log` if the core ever panics.
- **Menu > Copy Diagnostics** puts the version, the Mac, permissions, microphones, settings (never your key), the logs and the latest crash report on the clipboard and in `diagnostics.txt`. Attach it to an [issue](https://github.com/nhtera/oxidive/issues) when something breaks.
- The core is supervised: it is restarted after 1, 2 then 4 s if it stops, and left stopped with a clear note after 3 stops in a minute.

## Updates

Oxidive checks GitHub Releases a minute after launch and every 6 hours. A new version is installed only when its SHA-256 matches, it is signed by the same developer and notarized by Apple, and no task is running; then Oxidive relaunches. **Check for Updates** in the menu checks now.

Settings > General > Updates > Channel picks:

- **Stable:** versions that passed the live regression.
- **Beta:** every release as soon as it is out.

## Something else

Open an [issue on GitHub](https://github.com/nhtera/oxidive/issues) with the output of Copy Diagnostics.
