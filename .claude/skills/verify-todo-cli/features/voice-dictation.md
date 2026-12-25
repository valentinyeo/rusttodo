# Voice Dictation (Deepgram)

## Sub-features
- Key loading from `DEEPGRAM_API_KEY` env var or `deepgram.key` next to executable
- 16 kHz mono 16-bit PCM capture via Win32 `waveIn` (`WIM_DATA`)
- RIFF WAV framing and HTTPS upload via WinHTTP
- Full JSON transcript decoding from Deepgram `results.channels[0].alternatives[0].transcript`

## How to get to it (user POV)
Set `DEEPGRAM_API_KEY`, press `Ctrl+Alt+D` to record, press again to stop and add the transcribed task.

## Driving it with verify.py
Run `todopanel --self-test` and `cargo test` to verify WAV header framing, Deepgram JSON decoding with Unicode escapes, API key redaction in `Debug`, and exhaustive state-machine transitions without calling any paid external API.

## Gotchas
- Live microphone capture and live Deepgram API calls are never invoked in CI (zero paid API budget).
