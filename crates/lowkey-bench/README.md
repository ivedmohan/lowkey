# lowkey-bench

Every performance number in the Lowkey README comes from this tool. If a number is not in its output, it does not go in the docs.

## Commands

```sh
cargo run --release -p lowkey-bench -- install <pack>                     # download + sha256-verify + unpack a pack and the VAD
cargo run --release -p lowkey-bench -- file <pack> <lang> <wav> [threads] # full pass + streaming pass over a WAV (threads default 4)
cargo run --release -p lowkey-bench -- mic <pack> <lang> [seconds]        # live mic through lowkey-core (capture -> resample -> recognizer)
cargo run --release -p lowkey-bench -- level [seconds]                    # mic level check only, no model
```

Packs are installed into the same model directory the app uses (`<data dir>/lowkey/models`, see the main README), so a pack installed here is also visible to the app and the other way round. Pack ids are in `crates/lowkey-core/catalog.json` (for example `en-ru-uk`).

Always use `--release`; debug builds are unoptimised and their timings are not representative.

## Reproducing the README numbers

The README table was measured on a MacBook Air M4 on 2026-12-30 with the `en-ru-uk` pack, language `en`, on a 10.43 s English clip of synthetic speech from macOS text-to-speech.

1. Install the pack:

   ```sh
   cargo run --release -p lowkey-bench -- install en-ru-uk
   ```

2. Make a clip. `file` needs 16 kHz, mono, signed 16-bit WAV. On macOS:

   ```sh
   say -o en.aiff "Any English text that takes about ten seconds to say."
   afconvert -f WAVE -d LEI16@16000 -c 1 en.aiff en16k.wav
   ```

   The exact sentence used for the README clip is not checked in, so your audio length and numbers will differ somewhat. Any other 16 kHz mono s16 WAV works too (for example `ffmpeg -i in.mp3 -ar 16000 -ac 1 -c:a pcm_s16le en16k.wav`).

3. Run it, once with 4 threads and once with 1:

   ```sh
   cargo run --release -p lowkey-bench -- file en-ru-uk en bench/audio/en16k.wav 4
   cargo run --release -p lowkey-bench -- file en-ru-uk en bench/audio/en16k.wav 1
   ```

## Reading the output

```
pack=en-ru-uk lang=en threads=4 langs=["en", "ru", "uk"] load=125ms audio=10.43s rss_after_load=62MB
FILE   beam4: 0.097s  (107x realtime)
STREAM compute 1.070s for 10.43s audio (10x realtime), partial updates=30, first partial after 0.10s of audio
rss_end=120MB
```

(Each `FILE` and `STREAM` line is also followed by a `  -> <transcript>` line, left out above.)

- `load`: time to load the pack and VAD from disk.
- `rss_after_load` / `rss_end`: resident memory of the bench process (from `ps -o rss`) after loading, and at the end of the run.
- `FILE beam4`: one full-context decode of the whole clip with beam width 4. This is what the app runs when you release the key. `Nx realtime` is audio length divided by wall time.
- `STREAM compute`: total compute time to feed the clip to a streaming session in 100 ms chunks, as fast as possible. This is the live text shown while you hold the key. `partial updates` counts partial-result events; `first partial after` is how much audio had been fed when the first partial appeared (measured in 100 ms steps).

These are speed and memory numbers for one clip on one machine. They say nothing about accuracy; for word error rates see TinyASR's benchmark page: https://dkaraush.github.io/tinyasr/benchmark.html

Recorded runs live in `bench/results/`, one file per machine and date, written with `tee` from the exact commands above. The clip used in the README is `bench/audio/en16k.wav`.
