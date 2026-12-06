# Sound Engine

This page describes what BeatCraft does with a project to turn it into sound. The code is in
`src/engine.rs` (sequencer, mixer, export), `src/synth.rs` (voices and effects) and `src/model.rs`
(the timing and gain rules).

## Timing

Time inside a project is counted in ticks: 96 per quarter note, 24 per 1/16 step, 384 per bar.

```
samples per tick = sample rate * 15 / (tempo * 24)
```

At 44.1 kHz and 140 BPM that is 196.875 samples per tick, 4725 per step and 75600 per bar. The
tempo is clamped to 20 to 400 BPM before it is used.

The engine renders in chunks of **64 frames**. For each chunk it works out which ticks the chunk
covers and starts every note or step that falls inside it at the beginning of the chunk. A sound can
therefore start up to 64 frames (about 1.5 ms at 44.1 kHz) early, and never late.

A lit step plays for one step (24 ticks); a note plays for its length. Drums ignore the length and
end by themselves.

### Swing

The main swing is stored in whole percent (0.18 is 18%). Every odd 1/16 step (the 2nd, 4th, 6th, … of the pattern)
is delayed by

```
swing * half a step   (swing 1.0 = 12 ticks)
```

Piano-roll notes are delayed the same way if they start exactly on an odd step. Notes that start
between steps are not moved.

### Per-step pitch, pan and shift

Besides its velocity, every step of a channel has three values of its own, all 0 (neutral) unless
they are changed in the graph editor or with `step.set_param`:

- **Pitch**: whole semitones from -12 to 12, added to the channel's pitch. The kick, snare, clap and
  hats don't follow the channel's pitch; a step's pitch still tunes them (their tone and noise
  filters move by the same ratio).
- **Pan**: -1 (left) to 1 (right), added to the channel's pan; the sum is held to -1..1.
- **Shift**: 0 to 0.95 of a step, a delay added after swing (0.5 = 12 ticks). A shifted step never
  starts past the last tick of its pattern.

They apply to lit steps only; piano-roll notes are not affected. Projects saved before these values
existed open with every step neutral, so they sound the same.

### Pattern mode and song mode

- **Pattern mode** loops the current pattern. Its length is its step count or the end of its last
  note, whichever is longer, rounded up to whole beats and at least one bar.
- **Song mode** plays every clip on the playlist and loops at the end of the last clip, rounded up
  to whole bars (at least one bar). A muted playlist track is silent, and while any track is soloed only the soloed tracks play.
- A clip **loops** its pattern while the clip is longer than the pattern, and **cuts** it when the
  clip is shorter: anything that would start at or after the clip's end is not played.

### Automation

- An **automation clip** is a curve on a playlist track that drives one control: the master volume,
  the tempo, a channel's volume, pan or cutoff, or a mixer track's volume (and, from the command
  line, a mixer track's filter, delay or reverb amount). Values are 0 to 1 in the control's own
  range; before the first point and after the last the curve holds flat. Automation plays in **song
  mode only**.
- Each point has a **shape** for the segment that starts at it and runs to the next point (shift-click
  a point to cycle it): *Line* joins the two values with a straight line, *Hold* keeps the first value
  for the whole segment and jumps to the next at that point's tick, and *Smooth* eases in and out with
  the smoothstep `s = 3t² − 2t³` of the position `t` (0 to 1) along the segment, so the value is
  `a + (b − a) · s`. A 0 to 1 segment over 100 ticks is 0.5 at tick 50 as a line or a smooth curve, and
  0.25 against 0.15625 at tick 25. Lanes and clips share this.
- The curve is read once per 64-sample block. Where two clips with the same target overlap, the one
  added later wins; a clip wins over an automation lane. A clip on a muted playlist track does
  nothing. Outside every clip the control has its own value again.
- A control that automation moves shows a small purple dot, and says which clip moves it on hover
  and in its right-click menu: turning it then changes only the value used outside the clip.
- Tempo automation changes how fast the song plays; the WAV export follows it, and the MIDI export
  writes it as tempo changes.

## Gain

### Volume taper

Channel volumes and mixer faders share one cubic taper from a knob position `x` to a linear gain:

```
gain(x) = x^3          (0 for x <= 0)
```

A cube gives fine control at low levels: `gain(1) = 1` exactly (0 dB) and `gain(0.5)` is 0.125 (-18 dB).

- **Channel volume** `v` (0 to 1): `gain(v)`. The default is 0.8, which is about -5.8 dB.
- **Mixer fader** `v` (0 to 1): `gain(v / 0.8)`, so **0.8 is 0 dB** and the top of the fader (1.0) is
  `1.25^3`, about +5.8 dB of headroom. Below a gain of 0.00001 the fader reads minus infinity.

### Pan law

Pan `p` from -1 to 1 uses a constant-power law:

```
angle = (p + 1) * pi / 4
left = cos(angle)    right = sin(angle)
```

Centre is 0.7071 on each side, hard left is (1, 0), and left squared plus right squared is always 1.
Inserts and Master multiply the result by the square root of 2, so a centred insert passes the
signal at unity gain.

### The chain

```
voice -> channel volume * 0.8 -> channel pan -> insert bus
insert bus -> insert effects -> fader -> pan * sqrt(2) -> Master bus     (if not muted / soloed out)
Master bus -> Master effects -> Master fader * master VOL knob -> pan * sqrt(2) -> mute -> metronome -> clip to -1..1 -> output
```

- The fixed factor **0.8** after the channel volume is headroom, so a few channels at their
  default volume do not clip the Master.
- A channel's `insert` chooses its bus (0 plays straight into Master).
- An insert is silent if it is muted, or if any insert is soloed and it is not. Solo on Master
  does nothing.
- Master has two volume controls that multiply: its fader in the mixer and the VOL knob in the
  transport (the project's `master_volume`). Both are 0 dB at 0.8.
- Each channel's `pitch` plus the project's `master_pitch` transposes melodic instruments and the
  tom, in semitones.

### Limiter and clipping

A **soft limiter** slot rounds off peaks with `tanh` at its place in the slot order. Master has one by
default, so it runs before the Master fader and the VOL knob. The output is still clamped to -1 and 1
after that, so a level high enough to pass the limiter is cut hard at the output.

## Voices

- Every note or step starts a voice. When about **160** voices are sounding, the oldest one is
  dropped as each new one starts.
- **Drum choke:** a new hit on a drum channel ends the previous hit of the same channel, like a
  single sample that retriggers. A closed hat also ends any open-hat voice, on any channel.
- Melodic instruments are not choked. They use an envelope: attack is linear, decay and release
  are exponential, and a voice ends when its level falls below 0.0005.
- Voices that play from the computer keyboard are held until you let go of the key.
- Noise comes from a small fixed-seed generator, so rendering the same project twice gives the same
  audio.

### Instruments

| Instrument | How it is made |
|---|---|
| Kick | A sine whose pitch falls quickly from a high start, with a short click of noise, saturated with `tanh`; ends after 0.9 s |
| Snare | A sine body plus high-passed noise, both decaying; ends after 0.6 s |
| Clap | High-passed and low-passed noise with a few quick re-attacks in the first 30 ms, then a decay; ends after 0.6 s |
| Hat | High-passed noise with a very fast decay; ends after 1.2 s at most |
| Open hat | The same noise with a slow decay |
| Tom | A sine whose pitch falls slightly, decaying; follows the key and channel pitch |
| Sub bass | A sine an octave below the note plus a little band-limited saw, through a low-pass that closes quickly after the start |
| Saw lead | Three slightly detuned band-limited saws through a low-pass |
| Warm pad | The same three saws, more detuned, with a 0.45 s attack and long release |
| Pluck | A band-limited square and saw mix with a fast filter sweep and no sustain |
| E-keys | Two-operator FM: a modulator at twice the note's frequency with a decaying amount |
| 808 bass (`Sub808`) | A sine an octave below the note, with a pitch punch at the start that settles over about 25 ms, saturated with `tanh`. The `tone` setting adds drive |
| FM bell (`Bell`) | Glassy inharmonic two-operator FM: a carrier at the note and a modulator at 3.5 times the note, whose depth decays over about 0.2 s |
| Sampler | Plays a WAV file loaded into the channel (see below) |

The `tone` setting changes the character of the drums and the detune of the saws. The `cutoff`,
`reso` and envelope settings shape the melodic instruments and the Sampler; drum voices have no
filter, so a drum channel's cutoff can't be automated.

### Sampler

- A Sampler channel plays a mono or stereo WAV file (8, 16, 24 or 32-bit PCM, or 32-bit float) read
  into memory once. The project stores the path and the **root key**, never the audio.
- The root key (default 60, C5) plays the file at its own pitch; every semitone away from it reads
  the file 2^(1/12) times faster or slower. The file's own sample rate is converted to the engine's
  at the same time.
- Between two frames the value is a straight line (linear interpolation). Reading faster than one
  frame per output sample (a key above the root, or a file at a higher rate than the device) would
  fold the file's top octaves back down as inharmonic tones, so up to six lower **octave levels**
  of the file are made when it loads, each low-passed by a 31-tap Blackman-windowed sinc at 0.22 of
  its rate and kept at every other frame. A voice reads the two levels around log2 of its speed and
  blends them.
- The default envelope plays the file as it is while the note is held: attack 1 ms, decay 0.3 s,
  sustain 1, release 0.3 s. The voice ends at the end of the file.
- With the cutoff fully open (and no cutoff LFO) the file is played untouched. Below that it goes
  through the same low-pass as the other instruments. The filter always runs, and the output glides
  between the file and the filter over about 5 ms, as does the cutoff, so moving the cutoff across
  the top of its range or automating it while a note sounds does not click.

### LFO

Every channel has one sine LFO, restarted from zero by each note. Its rate is 0.05 to 20 Hz
(default 5 Hz) and its amount 0 to 1; at amount 0 (the default) it is off and the sound is exactly
as without it. It moves either the **pitch**, up to 2 semitones each way at amount 1, or the
**cutoff**, up to 3 octaves each way.

## Effects

Each mixer track runs its slots from first to last. An effect works only while it is loaded in a
slot of that track. Each kind runs once per track, in the first enabled slot that holds it; a slot
that is off, or whose mix is 0, is skipped. The slot's mix blends the effect with the dry signal.
The low-pass filter, echo delay and room reverb take their amounts from the track's `lowpass`,
`delay` and `reverb` values.

| Effect | What it does |
|---|---|
| Low-pass filter | A state-variable filter with a cutoff of `60 Hz * 2^(8.5 * amount)` (limited to 22% of the sample rate) and a little resonance. Amount 1 is open. The filter mode can also be high-pass or band-pass |
| 3-band EQ | A low shelf at 120 Hz, a peaking band at 1 kHz and a high shelf at 5.5 kHz, each from -12 to +12 dB (`eq_low`, `eq_mid`, `eq_high`) |
| Soft clipper | `tanh` saturation: the signal is driven 1 to 8 times (the `drive` setting, 0 to 1) and scaled back down to keep the level. A drive of 0 does nothing |
| Stereo chorus | Two short delays of about 14 ms, swept by about 5 ms at 0.75 Hz with the right channel a quarter cycle apart. The `chorus` amount is the wet level, up to 65% |
| Echo delay | A ping-pong delay with a feedback of 0.45. The delay time is a **dotted eighth note at the project tempo** (0.75 beats), at most 2 seconds. The amount is how loud the echoes are |
| Room reverb | A small reverb made of six comb filters and two all-pass filters. The amount is the wet level |
| Compressor | A feed-forward compressor with a hard knee. A stereo-linked peak detector feeds an envelope follower: the envelope rises at the attack time and falls at the release time. Above the threshold each dB of overshoot on the envelope leaves 1/ratio dB, and the makeup gain is added after that. The track's five `comp_*` settings set it; the slot's mix blends the result with the dry signal. With a **sidechain** source (`comp_sidechain`), the detector hears that other insert's output instead of its own track, so a kick can duck a pad; the source is always processed before the track it keys. An envelope that has decayed below 10^-9 is set to exactly 0 |
| Soft limiter | `tanh` rounds off peaks smoothly at its place in the slot order. Master has one by default |
| Phaser | Four first-order all-pass stages in series on each channel, `y = c·x + x₁ − c·y₁` with `c = (t − 1) / (t + 1)` and `t = tan(π · fc / sample rate)`. The corner `fc` sweeps exponentially between 300 Hz and 2400 Hz with a 0.4 Hz sine LFO, the right channel a quarter cycle ahead; `c` is recomputed every 32 samples. The last stage feeds back into the first at 0.5 × the amount. The output is `dry · (1 − 0.5w) + wet · 0.5w`, where `w` is the `phaser` amount times the slot's mix |
| Flanger | A short modulated delay per channel (12 ms of buffer): the delay is 3 ms + 2 ms · sin(LFO) with a 0.25 Hz LFO, the right channel a quarter cycle ahead, read with linear interpolation like the chorus. 0.6 × the amount of the delayed signal is written back into the line. The output is `dry · (1 − 0.5w) + wet · 0.5w`, where `w` is the `flanger` amount times the slot's mix |
| Noise gate | The stereo peak goes through an envelope follower with an instant rise and a 100 ms release. The gate opens when the envelope is above the threshold (`gate_threshold`, -80 to 0 dB) and closes once it has stayed below the threshold − 6 dB for a 20 ms hold. The gain moves toward 1 with a 2 ms time constant and toward 0 with an 80 ms one. The output is `dry · (1 − mix) + dry · gain · mix` |

The phaser, flanger and gate hold state that decays to zero; values below 1e-20 are flushed to 0 so no
subnormal numbers linger.

**Polarity invert.** The Ø button of a mixer track (`invert`) negates both channels of the track's
output after its whole slot chain, whether or not any effect is loaded.

## WAV export

`song.export_wav`, `beatcraft-cli render` and FILE, Export song to WAV all call the same code:

- The song is played **once** from the start in song mode, without looping, followed by a
  **2-second tail** so reverbs and echoes can die away. Nothing restarts at the end of the song.
- The file is stereo PCM with a standard 44-byte header, at 44.1 kHz (default) or 48 kHz, and 16-bit
  (default) or 24-bit. A 24-bit sample is three little-endian bytes of the two's-complement value, scaled
  so that full scale is 8388607. Both formats are PCM format tag 1 in the RIFF/WAVE `fmt ` chunk (source in
  `docs/PROVENANCE.md`). Rendered offline in 512-frame blocks (faster than real time).
- The length is the song length (whole bars up to the end of the last clip) plus 2 seconds, and the
  result's `seconds` is that length. A range (`from_bar`/`to_bar` or the loop range) renders the same
  sound cut to the range: the audio before the range is rendered and dropped, so tails that started
  earlier are kept. The range plus 2 seconds is the length.
- `measured_bpm` is the project's tempo measured back from the number of rendered frames, rounded to
  a whole number. It is `null` when that is outside 20 to 400, or when there is nothing to
  measure, so a 128.4 BPM project reports 128.0.
- A song too long for the 4 GiB WAV size limit is refused with `the song is too long for a WAV
  file`.
