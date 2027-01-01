# GStream Android 1.0: mobile UX

What was found on a phone-sized screen (emulator screenshots of `0b9296d`, and a Linux preview with
real touch events at 393×852), what the phone layout does about it, and the order of work.

## Found

| # | Problem | Why it matters |
| --- | --- | --- |
| 1 | A vertical swipe over a row of covers does nothing | The row takes every drag as the finger comes down. On Home most of the screen is rows |
| 2 | The first swipe after the start is lost | egui only lets areas be dragged once it has seen a touch |
| 3 | Navigation sits at the top | Out of reach of the thumb; it also covers page titles while scrolling |
| 4 | Search opens at the top, results run under the keyboard | The field is far from the hand, and nothing says there is more |
| 5 | The mini player is a floating window over the text | It covers what one reads, and its buttons are small |
| 6 | Rows have arrow buttons | Desktop controls; a finger swipes |
| 7 | "Choose the rows" is cut off on Home; the Tor pill covers buttons in the setup | Desktop widths on a phone |
| 8 | Panels (profile, libraries) drop from the top | Out of reach; built for 470 points of width |
| 9 | Stutter while scrolling | Measured below |

## Concept: the island moves to the thumb

One island, as before, but at the bottom, and it is the only chrome.

- **Dock.** A floating pill with Home, Discover, Search, Library and the account. The active entry widens
  into a capsule with its name, the others are icons: the highlight flows from one to the next. Not a
  full-width bar with captions.
- **Search** grows out of the dock into a field that rides on the keyboard, under the thumb. The results
  come up behind it. Back puts the field into the dock again, on the page one came from.
- **Messages** (toasts, things sent off) split off above the dock, so navigation stays.
- **Library and account** open as sheets that grow upwards from the dock.
- **Now playing** (music, or a film made small) is a bar that sits on the dock: picture, title, pause,
  close. A tap opens it.
- **Back** is the system's gesture; pages that can go back also have a button at the top left.
- While a page is scrolled down the dock draws itself in; scrolling up brings the names back.
- While the keyboard is open for another field, the dock is out of the way.

Everything is gated by `ui::TOUCH` (not Windows). The Windows interface doesn't change.

## Plan

1. **Gestures** — direction decided by movement, no accidental taps, fling catch. Headless egui tests.
2. **Measure** — frame times, textures, memory and requests, on the old and the new code.
3. **Dock** — the bottom island, sheets, now-playing bar, page spacing, back button.
4. **Search** — the field from the dock, keyboard insets followed frame by frame, exit animation.
5. **Performance** — what the measurements point at.
6. **Views** — Home, details, player, settings, library, setup, states.
7. **Tests** — emulator test for gestures, dock, search, keyboard, rotation, background, second screen size.
8. **Release** — version 1.0, store texts and pictures, privacy, licences, signing steps, release notes.
   Nothing is published and no key is made without the maintainer.

## Measured

The same walk through the app (scrolling Home up and down, rows sideways, titles, search), on the code
before (`da0e6ae`) and after, both with the meter of `perf.rs`, in the Linux preview with software rendering
at 393×852 points and 2.75× (a Pixel 5's size), against the test server with covers, empty cache, two runs
each. Numbers from a desktop CPU say how the two compare, not what a phone does.

| | before | after |
| --- | --- | --- |
| Textures held | 62 MB | 45 MB |
| Largest upload in one frame, after the start | 3.7 MB | 2.6 MB |
| Building a frame, median / 95th | 0.43 / 0.60 ms | 0.42 / 0.57 ms |
| Resident memory | 235 MB | 232 MB |
| Frames drawn in 10 s without input | 0 | 0 |

Forty rounds through Home, titles, a library and search: textures stayed near 65 MB; resident memory went
from 286 MB after eight rounds to 306 MB after forty, slower towards the end. Whether it stops there isn't
shown; memory over hours of use on a phone is on the checklist in `ANDROID.md`.

Smoothness on a real phone has not been measured.
