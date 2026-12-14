<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/title-dark.webp">
  <img src="docs/readme/title-light.webp" alt="Capio. Screenshots, screencasts and GIFs on your Mac and on Ubuntu." width="100%">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/take-dark.webp">
  <img src="docs/readme/take-light.webp" alt="One take: Control Command 2, an area of an invoice is selected, a box, a number, an arrow, a note and a blur are drawn, Return saves, and a link from the own server is copied." width="100%">
</picture>

<p align="center">
  <a href="https://github.com/Solutionmax/capio/releases/latest"><b>Download Capio 0.9.5</b></a> for Mac and Ubuntu
  &nbsp;·&nbsp; <a href="#install">Install</a>
  &nbsp;·&nbsp; <a href="#connect-it-to-amfora">Connect to Amfora</a>
  &nbsp;·&nbsp; <a href="#shortcuts">Shortcuts</a>
  &nbsp;·&nbsp; <a href="#build">Build</a>
</p>

<br>

### Draw before you save

Arrow, box, pen, text, highlight, numbers and blur, in five colours. Return saves the picture to `~/Capio` and puts it on your clipboard, with the text inside it made searchable.

<img src="docs/readme/closeup-draw.webp" alt="The drawing tools above a selected area of an invoice, with a box, a number, an arrow, a note and a blurred client name" width="100%">

### Record the call, both sides

Your microphone and the computer sound, from all apps or one, so a call in Meet, Slack or Teams has both sides. Your webcam sits in a bubble in the corner, and the bar shows the time, the size so far and both levels. Before it starts you see what a minute costs, then a countdown.

<img src="docs/readme/closeup-record.webp" alt="A call being recorded: red frame, webcam bubble, and the recording bar with 12:48, 201 MB, microphone and computer sound levels, pause, scissors and Stop" width="100%">

### Cut it right after

The scissors in the recording bar open Trim Video. Drag the ends and save. Nothing is encoded again, so a long recording is cut at once. Edit Image does the same for an older screenshot.

<img src="docs/readme/closeup-trim.webp" alt="Trim Video: a strip of frames with yellow handles, 0:10 of 0:12 kept, 220 KB instead of 263 KB" width="100%">

### Everything you took, one click away

The history sits under the icon in the menu bar, or in the top bar on Ubuntu. Search finds the text inside screenshots, every capture shows its size, and a public one shows how long its link lives.

<img src="docs/readme/closeup-history.webp" alt="The history under the menu bar icon: search, filters, captures with their size, two of them public with 7 and 5 days left" width="100%">

## What is in the box

- **Screenshots** as PNG or JPEG, at Retina or Normal size. Window screenshots with their shadow if you like.
- **Screencasts** as MP4 at Original, 1080p or 720p and 30 or 60 frames a second, with the microphone and the camera you choose, webcam bubble, pause and a ring around mouse clicks.
- **Computer sound** from all apps or one app. Microphone and computer sound end up in one sound track.
- **GIFs** at the width and the frames a second you choose.
- **Clipboard history**, off until you turn it on: the text and pictures you copy in a list at the mouse, with
  search and pins. Return pastes. Passwords from a password manager are left out and nothing leaves your computer.
- **Links from your own server**, made only when you ask, gone again after 7 days.
- **Updates in the app.** Capio looks for a new version when it starts and once a day, shows what is new and asks
  before it installs. A download is only installed when it carries Capio's own signature.
- **Permissions at a glance** in Settings, General: a dot per permission and the button that fixes it.
- **No account and no cloud of ours.** Capio talks to your computer, to the Amfora you name, and to GitHub for updates
  (switch that off in Settings, General).

## Every capture

| Capture | Mac | Ubuntu | File | You choose |
| --- | --- | --- | --- | --- |
| Window | `⌃⌘1` | `Alt Super 1` | PNG or JPEG | the window shadow, on or off |
| Area | `⌃⌘2` | `Alt Super 2` | PNG or JPEG | Retina or Normal; draw first |
| Quick screenshot | `⌃⌘3` | `Alt Super 3` | PNG or JPEG | saved when you let go |
| Screencast | `⌃⌘4` | `Alt Super 4` | MP4 | Original, 1080p or 720p; 30 or 60 fps; microphone, computer sound, webcam |
| GIF | `⌃⌘5` | `Alt Super 5` | GIF | width and frames a second |

Captures land in `~/Capio` and on your clipboard.

## Shortcuts

| Mac | Ubuntu | Action |
| --- | --- | --- |
| ⌃⌘1 | Alt Super 1 | Window screenshot: the window under the mouse |
| ⌃⌘2 | Alt Super 2 | Select an area, draw, Return saves |
| ⌃⌘3 | Alt Super 3 | Quick screenshot: drag and let go |
| ⌃⌘4 | Alt Super 4 | Screencast |
| ⌃⌘5 | Alt Super 5 | GIF |
| ⇧⌘V | Alt Super V | Clipboard history, when it is on in Settings, Clipboard |

Super is the key with the Windows logo on most PC keyboards. All six can be changed in Settings, Shortcuts.

## Install

### Mac

1. Download `Capio-<version>.zip` from [Releases](https://github.com/Solutionmax/capio/releases/latest), unzip it and
   move Capio to Applications.
2. Capio is signed with its own certificate, not through Apple. The first time, macOS refuses to open it: open
   System Settings, Privacy & Security, scroll down and choose **Open Anyway**.
3. Allow **Screen Recording** when macOS asks (System Settings, Privacy & Security, Screen & System Audio
   Recording). The microphone and the camera are only asked for when you turn them on.

Needs macOS 15 or later, on Apple silicon or Intel.

From 0.7.0 on Capio updates itself: a window says a new version is out, **Install Update** downloads it, checks
it and opens Capio again. Screen Recording stays allowed. Coming from 0.6, install 0.7.0 by hand one more time.

### Ubuntu

1. Download `capio_<version>_amd64.deb` from [Releases](https://github.com/Solutionmax/capio/releases/latest).
2. Install it in a terminal: `sudo apt install ./capio_<version>_amd64.deb`. apt brings what Capio needs along
   (GStreamer, PipeWire, Tesseract).
3. Log out and log in again, once. GNOME loads the Capio icon in the top bar and the shortcuts at login. After
   that Capio starts by itself when you log in (switch that off in Settings, General).
4. The first screencast asks which screen to share. Ubuntu remembers the answer.

Needs Ubuntu 24.04 or later with GNOME, on a 64 bit PC (amd64).

Capio for Ubuntu updates itself the same way. Ubuntu asks for your password before the new version is installed,
and the update is only installed when it carries Capio's own signature.

## Connect it to Amfora

Capio works without Amfora: captures are saved and copied. For links you need an
[Amfora](https://github.com/Solutionmax/amfora) installation, version 2.4 or later.

1. In Amfora open **Profile**, **API keys**, **New key** and choose **Full access**.
2. In Capio open Settings, Sharing. Fill in the address of your Amfora and the key, then **Save and test**.

The key is kept in your Keychain, on Ubuntu in your keyring. Turn on "Always create an external link" if every capture should get a link at
once.

## Build

On a Mac with Xcode: `./build.sh` runs the self test, builds a universal app (Apple silicon and Intel), draws the
icon, signs it and zips it to `build/`. Without a signing identity it signs ad hoc, and macOS then asks for Screen
Recording again after every build; `Tools/make-signing-identity.sh` makes an own identity once, which `build.sh`
picks up by itself. `./snapshot.sh` draws every screen to `build/shots/` off screen, without any permission
(`CAPIO_SNAPSHOT_SCALE=2 ./snapshot.sh` for Retina size).

On Ubuntu the app lives in `linux/`, in Rust with GTK 4 and GStreamer: `cargo test` and `cargo build --release`
there. `linux/packaging/Dockerfile.build` lists the packages it builds with, and `linux/packaging/make-deb.sh`
turns the binary into the .deb.

Live upload check against an Amfora, with a full access key on stdin:
`.build/release/capio-selftest --amfora https://files.example.net < key.txt`

## Layout

- `Sources/CapioCore`: geometry, annotations and their rendering, history index, Amfora client, quality choices,
  updater, icon. No AppKit.
- `Sources/Capio`: the app (overlay, action bar, recorder, toast, history, settings, updates, snapshot mode).
- `Sources/capio-selftest`: assert based checks (`swift run capio-selftest`).
- `linux/`: the Ubuntu app in Rust (capture, drawing, recording, history, Amfora, updates), with
  `linux/helper/` the GNOME Shell extension for the top bar icon and the shortcuts.

<p align="center">
  A <a href="https://solutionmax.net/">SolutionMAX</a> product
</p>
