# Text animation in the terminal UI

New text is animated while it streams in, then settles to its normal style. Choose an animation under **Menu > Settings > Text animation**. The menu plays a sample of the highlighted one.

| Name | Config value | Effect |
|---|---|---|
| Ember (default) | `ember` | Lands white-hot, throws a few sparks, then cools through orange and red |
| Silk | `silk` | Fades in softly, with a lavender sheen gliding over the newest lines |
| Decrypt | `decrypt` | Cipher characters lock into place |
| Stardust | `stardust` | Twinkling dots gather into letters |
| Off | `off` | Plain text |

The choice is saved in `~/.roder/config.toml`:

```toml
[tui]
stream_animation = "silk"
```

Animations never move text, and copied text is always the real text. Terminals without 24-bit color get the closest of their 256 colors.

## Cost

Run `make bench-stream-animation` to measure frame time and terminal output. On an Apple silicon Mac, a frame takes under 1 ms of the 33 ms between frames, including after a 30 KB reply. That is about the same as with animation off.

Arrival speed changes little, because Roder draws at a steady rate and limits how fast it reveals text. With Ember, after a 30 KB reply in a 120x50 pane:

| Text arrives at | Typical frame | Slowest frame | Terminal output |
|---|---|---|---|
| 10 characters/s | 0.23 ms | 0.65 ms | 37 KB/s |
| 200 characters/s | 0.28 ms | 0.74 ms | 200 KB/s |
| 1,000 characters/s | 0.35 ms | 0.62 ms | 750 KB/s |
| 5,000 characters/s | 0.35 ms | 0.62 ms | 940 KB/s |

Nothing is sent once the text has settled. On a slow SSH connection, use Off.

## How it works

The code is in `crates/roder-tui/src/app/stream_animation`. Each message remembers when its newest characters appeared. After the transcript is painted, the painter counts back from the end of the message to match those characters to cells, and the shader recolors them. A frame that only advances an animation reuses the cached layout.

To add an animation, extend `StreamAnimation` and `Shader::shade` in `effects.rs`. It may recolor a cell or swap in another one-column glyph, and must leave the cell alone after `settle_time`. The tests check both for every animation.
