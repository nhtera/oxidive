# Game mode

Settings > Actions & Safety > Game mode, off by default. Some games need reactions within tens of milliseconds, faster than any model can answer. In Game mode Oxidive runs a local reflex on your Mac that looks at the screen about every 20 ms and presses keys itself, with no model in the loop.

Each reflex finds the game area and the player on its own, measures speed, key lag and jump height from what it sees, and plays until the game ends.

| Reflex | For | Tested |
|---|---|---|
| `runner` | Side-scrolling jump games such as Chrome's dinosaur game | Tracks every obstacle and jumps on time to contact, through the night colours too |
| `flyer` | Fly-through-the-gap games such as Flappy Bird | Passed 28, 27 and 106 pipes in three games on a Mac |
| `tapper` | Games where notes fall onto targets | 146 of 146 notes within 50 ms on the test game |

## Limits

- The game page must have keyboard focus.
- The flyer's player must have colours the background lacks.
- The tapper needs targets that light up on a press, and has no held notes.

Turn-based games played with keys, such as 2048, don't need Game mode: the normal planner reads the board as text and plays several moves per reply.
