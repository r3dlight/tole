# Tôle

Plate reverb for Linux (CLAP and VST3), written in Rust with NIH-plug. *[Français](README.fr.md)*

![Tôle](docs/tole.fr.png)

A plate has no early reflections and no room: it is dense from the first instant, bright, and
keeps its lows longer than its highs. It is the classic reverb of vocals and snares.

## Controls

| Control | What it does | What it is for |
|---|---|---|
| Pre-delay | Time between the sound and the start of the plate (0 to 250 ms). | Sets the vocal apart from its reverb: consonants come through clean. |
| Decay | Time the middle takes to lose 60 dB (0.3 to 8 s). | Set it to the tempo: the tail must have fallen before the next phrase. |
| Lows, Highs | Decay of these bands against the middle. | Low highs: a dark plate that blends. High lows: a warm plate. |
| Low cut, High cut | What goes to the plate is filtered. | Keeps the bass clear, keeps the reverb from hissing on the "s". |
| Movement | The plate moves very slightly. | Keeps a long tail from ringing. |
| Width | Stereo width of the plate. | 0 %: behind the vocal, in the middle. |
| Ducking | The plate comes down while the sound plays. | A long reverb that does not cover the words. |
| Mix | Share of the plate in the output. | 10 to 30 % on the track; 100 % on an effect track. |

The graph shows the decay asked for in each band; the strip under it shows, over eight seconds,
what goes in and what the plate gives back. Each control says what it is for on hover. Six places
to start from (close vocal, ballad, snare, guitar, piano, thickness) set the controls and leave
the mix alone.

## How it is made

The sound waits for the pre-delay, is filtered, then dispersed (the highs run ahead of the lows,
as in steel) and made dense by four all-pass filters. It then goes round sixteen delay lines that
feed one another without loss; each line takes off at every turn what its length owes to the decay
asked for in each band. The times shown are therefore the ones heard: the tests measure them
within 15 % in the three bands.

## Install

```sh
cargo xtask bundle tole --release
cp packaging/install.sh target/bundled/ && sh target/bundled/install.sh        # CLAP, into ~/.clap
```

`TOLE_DEMO=1 target/release/tole-standalone --backend dummy` opens the interface alone, with a
snare and a plucked note into the plate.

## Known limits

- The defaults and the starting points are figures chosen on paper, then listened to in Bitwig
  Studio on a sung voice: starting points, to be set by ear for each song.
- The tail is a little less even than ideal noise (resonance peaks 5 dB higher); the movement
  smooths it.
- The plate is driven by the middle of the signal: the stereo place of the source is not found in
  the reverb, as on a real plate.
- `clap-validator`: the `state-reproducibility` tests fail, as for any NIH-plug plugin with
  parameters.

License: GPL-3.0-or-later.
