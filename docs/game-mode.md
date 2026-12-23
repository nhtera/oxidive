# Game mode

Settings > Actions & Safety > Game mode: **Auto** (the default: on for a task that plays a real-time game, off otherwise), **On** for every request to play, or **Off**. You can also say or type "turn on Game mode", "turn off Game mode" or "Game mode auto" ("bật chế độ game", "tắt chế độ game"), or use menu bar > Game mode.

## Playing by voice

With the game in front, say "play this" / "chơi trò này đi". With a Gemini key, one look tells a runner, a flying game or a platform level apart and its player starts at once. "Again" / "ván nữa" starts another round, and "stop" / "dừng" lets go of every key. Typing or moving the mouse always takes over.

## How it works

Some games need reactions within tens of milliseconds, faster than any model can answer. In Game mode Oxidive runs a local reflex on your Mac that looks at the screen about every 20 ms and presses keys itself, with no model in the loop.

Each reflex watches the game's own window (in a web page, only the game itself), finds the player on its own, measures speed, key lag and jump height from what it sees, and plays until the game ends.

| Reflex | For | Tested |
|---|---|---|
| `runner` | Side-scrolling jump games such as Chrome's dinosaur game, and platform levels | 300 s on the dinosaur runner (about 300 obstacles); tries of 48 to 59 s on a platform level |
| `flyer` | Fly-through-the-gap games such as Flappy Bird | Passed 28, 27 and 106 pipes in three games on a Mac |
| `tapper` | Games where notes fall onto targets | 146 of 146 notes within 50 ms on the test game |

## Limits

- The game page must have keyboard focus.
- The flyer's player must have colours the background lacks.
- The tapper needs targets that light up on a press, and has no held notes.

Turn-based games played with keys, such as 2048, don't need Game mode: the normal planner reads the board as text and plays several moves per reply.
