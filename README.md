# 🎸 bass-trainer

[![CI & Fedora RPM](https://github.com/jurienbay/bass-trainer/actions/workflows/ci.yml/badge.svg)](https://github.com/jurienbay/bass-trainer/actions/workflows/ci.yml)
[![Fedora RPM](https://shields.io)](https://github.com/jurienbay/bass-trainer/releases)

A terminal-based bass guitar trainer written in Rust using **Ratatui**,
**cpal**, and **rustfft**. It captures live audio from your bass, detects
low-end fundamentals using the **Harmonic Product Spectrum (HPS)** algorithm,
and guides you through interactive YAML lessons or free-play neck exploration.

---

## Features

* **Real-Time Bass Pitch Detection:** Purpose-built DSP pipeline tuned for the low bass range (`30 Hz – 400 Hz`), resisting octave-jump errors common on low E (`41.2 Hz`) and low B (`30.9 Hz`) strings.
* **Interactive 4-String Fretboard:** Visualizes target notes, vibrating strings, and unison/octave positions across frets `0–12`.
* **Live Harmonic Spectrum (`Sparkline`):** Real-time FFT magnitude plot of the `30 Hz – 400 Hz` bass frequency band.
* **Smooth Strobe Tuner & BPM Metronome:** Sub-bin cent accuracy indicator and monotonic beat clock synced to each lesson's tempo.
* **YAML Lesson Engine & Progress Tracking:** Author custom drills in `.yml` without recompiling, with automatic note-to-fret mapping and persistent completion checkmarks (`✓`).
* **Free-Play / Jam Mode:** Pluck any note to highlight every matching unison and octave across the neck.

---

## Mathematics & DSP Pipeline

Bass guitar signals present a unique signal-processing challenge: the physical
fundamental frequency ($f_0$) of a plucked bass string is often much weaker in
amplitude than its 2nd ($2f_0$) and 3rd ($3f_0$) harmonics, while its long
wavelength requires high spectral resolution.

Below is the mathematical pipeline executed on every `25 ms` analysis frame.

### Signal Conditioning & Noise Gate (RMS)

Incoming audio frames $x[n]$ are accumulated into a sliding ring buffer of
length $N = 8192$ samples. Before running any frequency transforms, the **Root
Mean Square (RMS)** amplitude is computed to gate out background hum and fret
noise:

$$\text{RMS} = \sqrt{\frac{1}{N} \sum_{n=0}^{N-1} x[n]^2}$$

If $\text{RMS} < 0.012$, the frame is treated as silence and pitch locking is bypassed.

---

### Spectral Leakage Reduction (Hann Window)

Because a finite $N$-sample slice of a continuous audio wave rarely contains an
exact integer number of periods, abrupt discontinuities at the buffer edges
smear energy across neighboring frequency bins (*spectral leakage*). To
suppress side-lobe leakage, the buffer is multiplied element-wise by a **Hann
window**:

$$w[n] = \frac{1}{2} \left(1 - \cos\left(\frac{2\pi n}{N - 1}\right)\right), \quad 0 \le n < N$$

$$x_w[n] = x[n] \cdot w[n]$$

---

### 2× Zero-Padding & Discrete Fourier Transform

To double spectral sampling density without adding any audio capture latency,
the `N = 8192` windowed samples are zero-padded to a buffer of length $M = 2N = 16{,}384$:

$$x_{\text{pad}}[n] = \begin{cases} x_w[n] & 0 \le n < N \\ 0 & N \le n < M \end{cases}$$

The padded buffer is transformed from the time domain into the complex frequency domain via the Fast Fourier Transform (`rustfft`):

$$X[k] = \sum_{n=0}^{M-1} x_{\text{pad}}[n] \, e^{-i \frac{2\pi}{M} k n}$$

The magnitude spectrum is extracted as $|X[k]| = \sqrt{\text{Re}(X[k])^2 + \text{Im}(X[k])^2}$. Each integer bin $k$ corresponds to a frequency spacing
of:

$$\Delta f = \frac{f_s}{M}$$

At a sample rate of $f_s = 48{,}000\text{ Hz}$ and padded FFT size $M = 16{,}384$,
each bin spans $\Delta f \approx 2.93\text{ Hz}$, preventing
harmonic misalignment on low notes like `A1` (`55.0 Hz`).

---

### Harmonic Product Spectrum (HPS)

A standard peak search on $|X[k]|$ frequently misidentifies a low `E1` (`41.2
Hz`) as `E2` (`82.4 Hz`) because the second harmonic carries more energy than
the fundamental.

The **Harmonic Product Spectrum** solves this by exploiting the harmonic series
of a vibrating string ($f_0, 2f_0, 3f_0, 4f_0$). By downsampling the magnitude
spectrum by integer factors $h \in \{1, 2, 3, 4\}$ and multiplying them
together, the overtones align directly on top of the true fundamental bin $k$:

$$\text{HPS}[k] = \prod_{h=1}^{4} |X[h \cdot k]| = |X[k]| \cdot |X[2k]| \cdot |X[3k]| \cdot |X[4k]|$$

* **Why it works:** At the true fundamental $k_0$, strong spectral peaks exist at $k_0, 2k_0, 3k_0,$ and $4k_0$, producing a massive product. At an octave error ($2k_0$), the term $|X[4 \cdot 2k_0]| = |X[8k_0]|$ is weak or absent, suppressing the false peak.
* **Search Bounds:** The peak bin $k_{\text{peak}} = \arg\max_k \text{HPS}[k]$ is constrained strictly to the bass fundamental range (`30 Hz` to `400 Hz`).

---

### Quadratic (Parabolic) Sub-Bin Interpolation

Because $\Delta f \approx 5.86\text{ Hz}$ is wider than the semitone spacing at
the bottom of the bass neck (`E1` at `41.20 Hz` vs. `F1` at `43.65 Hz` is only
`2.45 Hz` apart), integer bin indices are too coarse for tuning.

To achieve sub-bin precision, a parabola is fitted through the log-magnitudes of the peak bin and its two immediate neighbors:

$$y_{-1} = \ln(\text{HPS}[k_{\text{peak}} - 1]), \quad y_0 = \ln(\text{HPS}[k_{\text{peak}}]), \quad y_{+1} = \ln(\text{HPS}[k_{\text{peak}} + 1])$$

The fractional bin offset $\delta \in [-0.5, 0.5]$ of the true vertex is:

$$\delta = \frac{1}{2} \cdot \frac{y_{-1} - y_{+1}}{y_{-1} - 2y_0 + y_{+1}}$$

Yielding the interpolated fundamental frequency in Hertz:

$$f_{\text{est}} = (k_{\text{peak}} + \delta) \cdot \frac{f_s}{N}$$

---

### Logarithmic Pitch & Cents Mapping

Human pitch perception is logarithmic (each octave doubles in frequency). Using
standard `A4 = 440 Hz` equal temperament (MIDI note `69`), the continuous MIDI
note number $m$ is:

$$m = 69 + 12 \log_2\left(\frac{f_{\text{est}}}{440}\right)$$

Rounding to the nearest integer gives the discrete semitone $m_{\text{round}} = \lfloor m \rceil$, from which the pitch class, octave, and tuning deviation in
**cents** ($1\text{ semitone} = 100\text{ cents}$) are derived:

$$\text{pitch\\_class} = m_{\text{round}} \bmod 12, \qquad \text{octave} = \left\lfloor \frac{m_{\text{round}}}{12} \right\rfloor - 1$$

$$\text{cents} = 100 \cdot (m - m_{\text{round}})$$

A step in a lesson locks in when $\text{note}\_{\text{detected}} = \text{note}\_{\text{target}}$ and $|\text{cents}| \le 30$ for 3 consecutive
analysis frames (`~75 ms`).

---

### Automatic Fretboard Mapping

In standard 4-string bass tuning (`E1–A1–D2–G2`), the open strings correspond
to MIDI numbers $M_s \in \{28, 33, 38, 43\}$. For any target note with MIDI
number $m_{\text{target}}$, the fret offset on string $s$ is:

$$\text{fret}(s) = m_{\text{target}} - M_s$$

When `string` and `fret` are omitted in a YAML lesson, the engine evaluates all
strings where $0 \le \text{fret}(s) \le 12$ and selects the position that
minimizes $\text{fret}(s)$, naturally favoring comfortable open-position
fingerings.

---

## Controls

| Key | Action |
| :--- | :--- |
| **`f`** | Toggle **Free-Play / Jam Mode** (maps unisons `[..]` and octaves `(..)` live) |
| **`l`** | Open **Lesson Selector** (`↑`/`↓` or `j`/`k` to browse, `Enter` to load) |
| **`m`** | Pause / resume the visual **BPM Metronome** |
| **`r`** | Restart the current lesson |
| **`c`** | Clear the `✓` completion checkmark for the current lesson |
| **`n`** | Advance to the next lesson |
| **`q`** | Quit |

---

## Building & Installing

### Run from Source

Ensure ALSA development headers are installed on Linux (`alsa-lib-devel` on
Fedora, `libasound2-dev` on Debian/Ubuntu):

```bash
cargo run --release
```

## YAML Lesson Authoring Guide

Lessons are stored as `.yml` or `.yaml` files inside the `lessons/` directory
(or `/usr/share/bass-trainer/lessons/` when installed system-wide via RPM).
Lessons are loaded automatically at startup and sorted alphabetically by `id`.

### Schema Reference

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| **`id`** | `string` | Yes | Unique identifier used for sorting and tracking `✓` completion in `progress.yml`. |
| **`title`** | `string` | Yes | Display name shown in the header and `[l]` Lesson Selector menu. |
| **`difficulty`** | `string` | Yes | Label such as `"Beginner"`, `"Intermediate"`, or `"Advanced"`. |
| **`tempo_bpm`** | `integer` | Yes | Tempo in beats per minute driving the visual metronome pulse. |
| **`description`** | `string` | Yes | Short summary displayed below the lesson title. |
| **`steps`** | `list` | Yes | Ordered sequence of target notes (`LessonStep` objects). |

#### Step Fields (`steps[]`)

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| **`note`** | `string` | Yes | Target pitch in scientific pitch notation using sharps (e.g., `"E1"`, `"C#2"`, `"G3"`). |
| **`string`** | `integer` | No | Bass string number: `1` (`G`), `2` (`D`), `3` (`A`), or `4` (`E`). Auto-mapped if omitted. |
| **`fret`** | `integer` | No | Fret number (`0` to `12`). Auto-mapped to the lowest playable fret if omitted. |
| **`technique`** | `string` | No | Articulation cue (`"SLAP"`, `"POP"`, `"HAMMER"`, `"PULLOFF"`, `"SLIDE"`, or `"PLUCK"`). |
| **`hint`** | `string` | No | Finger placement or muting tip shown in the bottom **Guide** panel. |

#### Supported `technique` Values

| Value | Fretboard Icon | Highlight Color | Description |
| :--- | :--- | :--- | :--- |
| **`"SLAP"`** | `S` (e.g., `SF1\|`) | Magenta | Thumb slap strike near the end of the fretboard. |
| **`"POP"`** | `P` (e.g., `PF2\|`) | Yellow | Index/middle finger snap under the `D` or `G` string. |
| **`"HAMMER"`** | `H` (e.g., `HA2\|`) | Cyan | Left-hand hammer-on without re-plucking. |
| **`"PULLOFF"`** | `p` (e.g., `pG2\|`) | Cyan | Left-hand pull-off (also accepts `"PULL_OFF"` or `"PULL-OFF"`). |
| **`"SLIDE"`** | `/` (e.g., `/D3\|`) | Cyan | Slide into the target fret. |
| **`"PLUCK"`** | *(none)* (`[C2]`) | Green | Standard fingerstyle or pick pluck (default when omitted). |

---

### Example Custom Lesson (`lessons/08_custom_riff.yml`)

```yaml
id: "08-custom-riff"
title: "Syncopated Root-Fifth Groove"
difficulty: "Intermediate"
tempo_bpm: 95
description: "Practice alternating between open-position roots and fifths."

steps:
  # Minimal step: automatically maps to open E string (string 4, fret 0)
  - note: "E1"
    hint: "Open E string — pluck firmly with index finger"

  # Partial override: forces B1 on the E string (7th fret) instead of A string (2nd fret)
  - note: "B1"
    string: 4
    hint: "Shift up to 7th fret on the E string"

  # Full explicit position
  - note: "D2"
    string: 3
    fret: 5
    hint: "Index finger on A string, 5th fret"

  - note: "E2"
    string: 3
    fret: 7
    hint: "Ring finger on A string, 7th fret"
```
