# Voice

Settings > Voice has a **Mode** choice:

- **Push to talk** (default): hold **Right Option**, speak, let go to send.
- **Hands free**: just speak. A short pause sends it. Best in a quiet place. Oxidive does not listen while it is talking itself.
- **Off**.

## Talk over a running task

Holding the talk key while a task runs pauses its actions at once. When you let go, what you said reaches the planner with a fresh look, and the actions it planned before your words are skipped. A short phrase that means stop ("stop", "dừng lại", "thôi đi", "huỷ") ends the task.

## Start while you are still talking

With **Start while I'm still talking** on (Settings > Voice), a finished part of a spoken task that is a plain, safe command starts before you finish. "Open Calculator … and compute 12 times 7" opens Calculator during your pause. Sending, paying, deleting, closing and typing never start early. It needs on-device speech recognition for your language: English has it; Vietnamese on macOS 15 does not, so it stays off there.

## Speech to text

- **Gemini Live** (default, fastest): your audio goes straight to Gemini Live with the task.
- **The Mac's built-in recognizer**.
- **Gemini transcription**.
- **Whisper on your Mac**.
- **Vietnamese on this Mac**: a one-click download of about 57 MB (sherpa-onnx zipformer). Spoken Vietnamese is recognized on the Mac in about a quarter of a second, with no key.

## Language

Oxidive answers, asks and speaks in the language chosen in Settings > Voice, and searches in it too. The interface itself can be English or Vietnamese (Settings > General > Interface language).

## Spoken replies

Read replies aloud with a Gemini voice (natural, streamed), the Mac's own voice (offline), or turn them off.

## Microphones

Settings > Voice > Microphone lists every input. A chosen microphone that is unplugged falls back to the system default. Bluetooth microphones such as AirPods can take 2 to 3 s to come up the first time; if no sound arrives, Oxidive restarts the microphone, and after two tries uses the Mac's own microphone for that request.
