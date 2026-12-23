# Overview

Oxidive is a macOS menu-bar app that does what you ask on your screen while you watch. Type a task or say it, and Oxidive clicks, types and scrolls through your real apps until the task is done, then shows a card with the result.

It is open source under the Apache License 2.0, free, and runs on macOS 14 or later on Apple silicon.

![Asked in Vietnamese to turn on dark mode, Oxidive has opened System Settings and is clicking Dark](images/say-it.jpg)

## How it works

Each step, Oxidive looks at the screen and lists the controls of the app in front by their real names, through macOS Accessibility. A planner model picks the next actions. Oxidive finds each target by its name, checks the action against your safety settings, acts, and waits for the screen to settle before it looks again.

- **Finds controls by name first.** A click on "Save" goes to the control Accessibility calls Save. Pixels only break ties, and an optional local pointing model helps when an app exposes no names.
- **Fast first step.** With Gemini Live, a session opens as soon as the bar opens, so the first action usually starts within a second.
- **A stronger model when it helps.** Multi-step tasks write a short plan with a stronger model once, then Gemini Live carries it out. If Live gets stuck, the stronger model takes over from the screen as it is.
- **Your pointer stays yours.** In background mode Oxidive acts through Accessibility, so you can keep working in another app.

The app is a Swift menu-bar shell around a Rust core. The two talk over a pipe, and the core is restarted if it ever stops. See [Development](DEVELOPMENT.md) for the details.

## What you can ask

- "Open Bluetooth settings, then Displays"
- "Open Calculator and compute 1234 times 56"
- "Open example.com and tell me the main heading"
- "Create a folder named Trips on the Desktop, then save a TextEdit note in it"
- "Mở Cài đặt hệ thống rồi vào mục Bluetooth" (Vietnamese works too)
- "Where is Wi-Fi in System Settings? Show me" (Guide mode points instead of clicking)
- Point at something and ask "What does this do?"
- "Scroll down", "jump to the pricing section", "next slide" (page and slide commands run at once)
- "Play this" with a game in front (Game mode)
- "Now send it to Lan too" (a follow-up: Oxidive remembers your last five requests for 30 minutes)

## Status

Oxidive is beta software. It works on everyday tasks and is still rough on complex ones, such as big editors with many panels. It acts on your real Mac, so try it on things you can undo first.

Known limits:

- Only the main display is used.
- An iPhone app that drives your Mac from your phone is coming soon. It is not available yet.
- Complex editors can take many steps or miss one.
- Each release is checked against a live regression of about 35 tasks before it reaches the Stable channel. The [Changelog](CHANGELOG.md) lists the results, including the tasks that failed.
