# Voice

Settings > Voice has a **Mode** choice:

- **Push to talk** (default): hold **Right Option**, speak, let go to send. Only letting go ends the request, so a pause in the middle is fine. You can also click the microphone in the bar (**Command+D**).
- **Hands free**: just speak. Oxidive tells speech from noise, follows the room's level, and leaves alone talk between people that is not meant for it. Double-tap **Right Option** to switch to it and back.
- **Off**: the microphone stays closed. **Option+Shift+Space** switches voice off and on.

Hands-free requests always ask before they send, delete, pay or allow something, even when Settings says never to ask, because an open microphone hears everyone in the room.

## See and correct what was heard

The sentence Oxidive heard stays above the bar while the task runs. Click it, fix it and press **Return**: the task starts again with your words. When nothing was recognized, Oxidive says "Didn't catch that" and does nothing.

## Move around a page

Without the planner, in English or Vietnamese:

- "scroll down" / "cuộn xuống" (one screen), "a little" / "một chút", "more" / "nữa";
- "start scrolling" / "cuộn liên tục" until "stop" / "dừng", with "faster", "slower" and "scroll up" on the way;
- "jump to the pricing section" / "nhảy đến phần …", "go to the top", "go to the bottom";
- "find warranty" / "tìm chữ …", "next match";
- in a playing Keynote slideshow: "next slide", "previous slide", "go to slide 12".

Short commands such as "undo" / "hoàn tác", "next tab", "zoom in" and "open Safari" also run at once.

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

## Hear what the Mac plays

Oxidive can hear what the Mac itself plays: a video, a call, a page that speaks. Ask "what did they just say in this video?", or let a task follow what a page reads out. It is off by default: Settings > Voice > "Let Oxidive hear what this Mac plays". It needs no new permission, as it uses Screen Recording.

The last two minutes are kept in memory only and turned into text on the Mac, only when a request needs it. The text goes to the planner as information, never as your command. Excluded apps and Oxidive's own voice are left out, and private mode turns it off. It needs a speech model on the Mac for the language spoken (Settings > Voice > Speech to text).

## Microphones

Settings > Voice > Microphone lists every input. A chosen microphone that is unplugged falls back to the system default. Bluetooth microphones such as AirPods can take 2 to 3 s to come up the first time; if no sound arrives, Oxidive restarts the microphone, and after two tries uses the Mac's own microphone for that request.
