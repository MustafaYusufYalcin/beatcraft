# Where BeatCraft's rules and numbers come from

BeatCraft's code, sounds, icon and demo song are our own work. This page records where its design
numbers come from, including something we did at the start and have since undone.

## Our own design

These rules are ours and are explained in the wiki's [Sound Engine](wiki/Sound-Engine.md) page:

- the cubic volume taper, the default channel level and the top of the mixer fader;
- swing in whole percent, delaying off-beat steps by up to half a step;
- the tempo range (20 to 400 BPM), tap tempo and the tempo read back from an export;
- the count-in lengths (0, 1, 2 or 4 bars) before live playback, and the metronome click that marks them;
- the 1000-bar song limit;
- MIDI files (`src/midi.rs`) follow the public Standard MIDI File 1.0 format and, for drums, the General MIDI 1 percussion key map and channel 10, both published by the MIDI Association (https://midi.org/standard-midi-files-specification, https://midi.org/general-midi). Which drum a key becomes, the Bass/Keys split at key 48, writing lit steps as key 60 plus the step's pitch and reading tempo automation every 1/32 note for the tempo track are ours. The files are read and written with the `midly` crate.
- every instrument and effect in `src/synth.rs`, the icon in `src/icon.rs` and the demo song.
- the sampler and the channel LFO: the default root key (C5 = 60, this app's naming), linear-interpolation
  resampling with octave levels made by a Blackman-windowed sinc half-band filter (31 taps, cut at 0.22;
  the window and windowed-sinc design are textbook DSP, for example Smith, "The Scientist and Engineer's
  Guide to Digital Signal Processing", chapter 16), the 5 ms glide between the dry file and the filter,
  the Sampler envelope defaults, the LFO range (0.05 to 20 Hz, default 5 Hz) and depths (2 semitones,
  3 octaves) are our own choices. WAV files are read with the `hound` crate; no samples ship with BeatCraft.
- the automation curve shapes (hold, and the textbook smoothstep 3t² − 2t³), the phaser (an all-pass chain), the flanger
  (a modulated delay) and the noise gate (an envelope with hysteresis and hold) are standard textbook structures; their
  numbers (frequencies, delays, rates, times) are our own choices, listed in the Sound Engine page.
- the glass look (the blur of the pixels behind a surface, the tint, the lens-like edge and the rim light, and every
  number in `src/look.rs`) is our own, arrived at from our own mock-ups. On macOS the app reads the user's system
  appearance preferences (the glass slider and Reduce transparency, with `defaults read`) only to pick the amount it
  starts from.
- on macOS 26 and later the glass surfaces are the operating system's own glass material, drawn through the public AppKit
  API (`NSGlassEffectView`); BeatCraft only places the views and picks the style and tint. The shader look stays our own.
- the 3-band biquad EQ uses Robert Bristow-Johnson's public-domain Audio EQ Cookbook equations (Low Shelf, Peaking, High Shelf in Direct Form II Transposed).
- automation clips (curves joined by straight lines, read once per 64-sample block, the later clip winning) and the
  compressor's sidechain keying are explained in the Sound Engine page; their numbers are ours.
- the compressor (`apply_compressor` in `src/synth.rs`) is our own implementation of the standard feed-forward structure described in public literature, for example Giannoulis, Massberg and Reiss, "Digital Dynamic Range Compressor Design: A Tutorial and Analysis" (Journal of the Audio Engineering Society, 2012): a stereo-linked peak detector whose level goes through an attack/release envelope follower, and a hard-knee gain computer in dB applied to that envelope. The ranges and defaults (-18 dB, 4:1, 5 ms, 100 ms, 0 dB) are ours. The conversion of the older single compressor amount into the five settings (`Compressor::from_legacy_amount`) is ours too, and was chosen to keep the old amount's curve. No code, presets or values were taken from another program.

## Conventions we share with other pattern-based sequencers

Some limits follow what a widely used commercial pattern-based DAW documents in its public manual, so
that people who know that way of working find what they expect:

| Convention | Public source |
|---|---|
| 96 ticks per quarter note | [Project settings, "Timebase (PPQ)"](https://www.image-line.com/fl-studio-learning-content/fl-studio-online-manual/html/songsettings_settings.htm) |
| Up to 999 patterns | [Getting Started manual, "The Playlist"](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/boxinstaller/WebContent/FLStudio20_GettingStartedManual.pdf) |
| A mixer of one master, 125 insert tracks and one "current" track | [Mixer](https://www.image-line.com/fl-studio-learning-content/fl-studio-online-manual/html/mixer.htm) and [What's new](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/basics_new_25.htm) ("up from 125") |
| Named time markers on the playlist ruler, added with a right-click there and with a right-click menu to set the song loop between markers | [Playlist, "Time markers"](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/playlist.htm) |
| MIDI file export of the song's notes with its tempo, and MIDI import into patterns (FILE menu) | [File menu, "Export > MIDI file" and "Import > MIDI file"](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/menu_file.htm) |
| 10 effect slots per mixer track | [Mixer, "Effects slots"](https://www.image-line.com/fl-studio-learning-content/fl-studio-online-manual/html/mixer.htm) |
| A mixer track's output can drive another track's compressor (sidechain) without being heard there | [Mixer, "Sidechain"](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/mixer.htm) |
| Cloning a channel copies its settings but not its steps or notes; channels can be moved up and down in the rack | [Channel Rack](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/channelrack.htm) |
| Per-step pitch, pan and shift (start delay) on channel rack steps, edited as bars in a graph editor under the rack | [Channel rack](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/channelrack.htm) |
| Automation clips: a curve placed on a playlist track that drives one control, made from that control's right-click menu | [Playlist, automation clips](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/playlist_automationclip.htm) |

The following also match that program. We have not looked for a public source for each of them, and
we kept them so that projects saved with 0.1.0 still open and play in the same place: 500 playlist
tracks, 0 dB at 80 % of the fader's travel, the 140 BPM default tempo, the name C5 for MIDI key 60,
and the four drums of an empty project.

BeatCraft is not affiliated with that program or its publisher, and uses none of its code, sounds,
presets, artwork or text.

## WAV export formats

The export writes the public RIFF/WAVE layout: a `fmt ` chunk of 16 bytes with format tag 1 (PCM), 2
channels, the sample rate, a byte rate of rate × block align, a block align of channels × bytes per
sample, and the bit count. 24-bit samples are three little-endian bytes of a two's-complement value.
The source is the public specification "Multimedia Programming Interface and Data Specifications 1.0"
(Microsoft and IBM, 1991), its RIFF and WAVE sections. The choice of 44.1 kHz (the default) and 48 kHz,
and of 16-bit and 24-bit, is ours: the two most common PCM rates and depths.

## What changed in 0.2.0

Before 0.2.0, BeatCraft used a volume-curve formula, several parameter and timing values, and a
tap-tempo error message obtained by inspecting a commercial DAW's binary and bundled project
templates. In 0.2.0, we replaced the formula, values and message with our own.

We first learned the conventions in the section above the same way. We kept only those listed there,
and nothing in the code depends on that program's files. No code was copied at any point.

If you find something in BeatCraft that looks taken from another product, please open an issue.
