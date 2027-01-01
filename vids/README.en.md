<picture><source media="(prefers-color-scheme: dark)" srcset="../site/assets/brand/vids-logo-fond-sombre.svg"><img src="../site/assets/brand/vids-logo.svg" alt="OpenVids" height="56"></picture>

[Version française](README.md)

Free, open source video editor (GPL-3.0-only), 100% local: no account, no telemetry, no connection. Windows 10/11 x64.

![Vids, Open's video editor](../site/en/vids/captures/monter.webp)

## What it does
Drop in your videos, they line up one after the other, and five spaces are enough: **Edit** (cut, shorten, blend), **Picture** (looks, light, framing, stabilisation, green screen), **Sound** (volume, music that dips when someone speaks, voice-over), **Text** (animated titles, subtitles written for you), **Export** (YouTube, TikTok and Reels, square Instagram, with the file size).

The **Expert** switch shows everything else, on the same project, and Vids remembers it:
- **Editing**: source and program monitors, insert and overwrite, three- and four-point editing, ripple, roll, slip, slide, J-K-L, markers, nested sequences, adjustment layers, variable speed, freeze frame, reverse, multicam synced by sound, proxies and rendered ranges made in the background.
- **Picture**: everything can be animated with keyframes and curves. Crop, blend modes, transitions, masks, green screen, stabilisation, blur, sharpen, grain, vignette. Wheels, curves, hue by hue, `.cube` LUTs, waveform, vectorscope, histogram. HDR phone videos are converted.
- **Sound**: mixer, automation, equaliser, compressor, limiter, noise reduction, LUFS metering, normalisation.
- **Text**: titles, shapes, credits, SRT and VTT subtitles, on-device transcription in 16 languages.
- **Comfort**: custom shortcuts, Ctrl+K palette, workspaces, export queue, scene and silence detection, round trip with OpenPics, exchange through OpenTimelineIO, XML (Final Cut 7) and EDL.

**In**: MP4, MOV, MKV, WebM, MTS, AVI, common sounds and images, including vertical and variable frame rate phone videos and interlaced camcorder footage. **Out**: H.264, H.265, AV1, ProRes, DNxHR, WebM, GIF, PNG sequence, M4A, MP3, WAV, FLAC.

A project is an `.ovid` file, plain readable JSON. Vids keeps a safety copy every fifteen seconds and offers it after a crash.

## Known limits
- Unsigned binaries: Windows shows a warning, and Smart App Control blocks them.
- **Never tried on a real graphics card**: 4K smoothness, hardware decoding (D3D11VA) and hardware encoders (NVENC, Quick Sync, AMF) still have to be checked. Without them, Vids uses the processor.
- Export is Rec.709, 8-bit (10-bit for ProRes): no HDR output.
- No camera RAW (BRAW, R3D, ARRIRAW), no external effect plug-ins (VST, OFX).
- Sound is stereo: no 5.1.
- Transcription gets names, noise and overlapping voices wrong: read it over. It needs an AVX2 processor (2013 or later).
- No object tracking: masks move with keyframes.
- Exchanges with other software carry the cuts, not the effects. Vids tells you what won't make it.
- One person at a time on a project: no team work.

## Building
```bash
bash ffmpeg/construire.sh linux        # or windows: FFmpeg, once
export LD_LIBRARY_PATH=$PWD/ffmpeg/sortie/lib
cargo test --workspace --exclude openvids-app
cargo test -p openvids-app --no-default-features
```
The Windows application, installers and publishing: [`docs/RELEASE.md`](docs/RELEASE.md). End-to-end runs, screenshots and the film: [`tools/README.md`](tools/README.md). How it's made: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md), including codec licences and patents. What was tried and what wasn't: [`docs/AVANCEMENT.md`](docs/AVANCEMENT.md). These documents are in French.
