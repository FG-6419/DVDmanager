# DVDmanager

**English** | [Deutsch](README.de.md)

DVDmanager is a Windows program for **your own, unprotected video DVDs**. It shrinks DVDs to fit a blank disc, rearranges titles, cuts them and writes the result as a DVD, an ISO image or a video file. Video and audio are not re-encoded, except at frame-accurate cut points and fades.

The program deliberately does not process copy-protected DVDs (CSS).

## Features

**Shrink (whole DVD)**
- Fits a DVD 9 onto a DVD 5 blank (4.7 GB) or onto a custom target size.
- Video is requantized instead of re-encoded; menus and structure are kept.
- For each title, audio track and subtitle you choose what to keep and how much to shrink.

**Re-author**
- Combine titles and chapters into a new DVD in your own order.
- Cut at keyframes (no re-encoding) or frame-accurately.
- Two cut modes: "Keep" (only the marked range stays) and "Cut out" (the marked range is removed and the parts before and after join seamlessly, optionally with a fade at the seam). The removed piece is dimmed in the preview.
- Fades from and to black or white, optionally including the audio, with separate durations for fade-in and fade-out.
- Split entries at a cut or at chapters, merge marked entries, rename entries.
- Scene detection: split a title at scene changes.
- Chapter editor with your own chapter markers. The minimum gap between two markers is adjustable (from 0.5 s); markers placed too close ask before replacing. Optionally every cut starts a chapter, and all cuts play as one title.
- Per title: play audio from one side on both speakers (Dolby Digital and MPEG audio), correct an audio delay, choose the camera angle.
- Clean audio at cut points: partial audio frames are removed, and a short fade prevents clicks.

**Sources**
- DVD drive, VIDEO_TS folder, ISO image.
- One or several VOB and MPEG-2 files, and MKV files with MPEG-2 video. They are repacked into a DVD structure without re-encoding.

**Output**
- DVD folder (VIDEO_TS), ISO image, or straight to a blank disc (via the Windows disc burner).
- A single VOB file, a plain MPEG-2 file or an MKV file with all audio and subtitle tracks. In the MKV every entry starts a chapter and gives it its name, plus your own markers and the DVD's chapters. A cover picture can be embedded and shown for a few seconds as an intro.
- Optionally one file per entry, with a name template; file extensions in upper or lower case.
- After the export, the output is checked automatically for broken audio frames and time jumps; "Check file" does the same for existing files.
- Optionally an overview picture (JPG) with thumbnails at an adjustable interval.

**Split cover scans**
- A scanned, unfolded DVD cover is rotated upright, freed of the scanner border and split into front and back ("Name_a.jpg" front, "Name_b.jpg" back, each 1000 pixels wide).
- Scans placed at an angle are straightened automatically (up to 5°, adjustable by hand).
- Border and spine are detected automatically; the spine can be removed or kept. The frames for front and back can be resized at their edges and corners and moved.
- Several scans at once: browse through them, mark each one and save the marked ones in the background.
- Brightness, contrast, hue and saturation per scan, plus automatic enhancement (levels correction).

**Usage**
- Preview with audio and a zoomable timeline with stills and an audio level graph, "Play all cuts" and "Listen to transition".
- Undo and redo for all changes (Ctrl+Z, Ctrl+Y).
- Save and load projects, with recent ones on the start page; queue for several DVDs.
- Unsaved work is backed up automatically and offered again after a crash.
- The open source and project file are locked against accidental deletion.
- User interface in German and English, light and dark.

## Building

You need [Rust](https://www.rust-lang.org/) (stable).

```bash
cargo build --release
```

The program is then at `target/release/dvdmanager.exe`. Run the tests with `cargo test`; they use a built-in sample DVD.

## Changes

What changed in which version is listed in [CHANGELOG.md](CHANGELOG.md) (in German) and in the program under "About".
