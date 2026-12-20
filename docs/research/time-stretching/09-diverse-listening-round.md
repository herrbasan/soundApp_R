# Diverse listening round — candidate v1

Status: **candidate v1 rejected: owner identified it as worse in every non-tie real pair in both diverse rounds**. R3 is clearly preferred. The candidate remains unintegrated; the next step is a DSP architecture correction, not integration.
Date: 2026-12-19.

## Corpus

Source directory: `H:\Diverse_Test_Files`.

- 17 source files: 3 audiobooks, 1 atmosphere recording, and 13 music tracks across acoustic, orchestral, vocal, electronic, and polyphonic material.
- Deterministic 12 s active excerpts, 48 kHz stereo PCM16.
- One fixed linear gain per excerpt to sample peak 0.5 (−6.02 dBFS); no dynamics processing.
- Original files unchanged; generated audio remains under `target/` and is not committed.
- Source/output hashes and excerpt provenance recorded in `target/quality-lab/corpus/manifest.json`.

Quality-lab verification: **26/26 self-tests**, including discovery, classification, window choice, headroom gain, balanced slot assignment, browser-state simulation, and null-control validity.

## Comparison run

Run: **`20261219-090559_diverse_dc7b48`**.

- 17 items × 8 pitch/tempo cells × 2 systems = **272 renders**.
- **0 hard failures and 0 skipped cells**.
- 40 flagged cells; heuristic flags are listening pointers, not quality verdicts.
- The earlier hot-master run `20261219-085856_diverse_1871bb` is invalid for comparisons because both engines hit clipping gates before corpus headroom correction.

## Selected owner test

One bundle with 7 real pairs plus 1 randomized R3-vs-R3 null control:

- `div_edward_shearmur_kpax__p+0__t0.50` — orchestral, half speed.
- `div_bruno_mars_24k_magic__p+0__t0.50` — electronic/polyphonic, half speed.
- `div_absolution_gap__p+0__t1.25` — audiobook, faster.
- `div_annie_lennox_thousand_things__p+5__t1.25` — vocal, pitch up and faster.
- `div_frou_frou_flicks__p+0__t0.80` — electronic/vocal, slower.
- `div_america_last_unicorn__p+0__t0.80` — acoustic/vocal, slower.
- `div_atmo_marienplatz__p+0__t0.80` — atmosphere, slower; deliberately included without a quality flag.

Balanced assignment verified on the actual key: candidate appears in slot 1 four times and slot 2 three times. Null-control WAVs are byte-identical. Browser verification: all 16 audio elements have valid nonzero durations, loop enabled, and exclusive playback.

Serve the run:

```powershell
python -m http.server 8767 --bind 127.0.0.1 --directory target\quality-lab\runs\20261219-090559_diverse_dc7b48
```

Open: http://127.0.0.1:8767/ab/bundle_1/index.html

For each pair, answer **1**, **2**, or **same** to "Which sounds more natural?" Confidence and short notes are optional. Useful notes identify attack doubling, metallic/phasey tone, voice/formant changes, stereo movement, or noise modulation.

Answers: `target/quality-lab/runs/20261219-090559_diverse_dc7b48/ab/answers_1.json`.
Do not open `key_1.json` before answering.

Score:

```powershell
python scripts\quality_lab\lab.py score --run 20261219-090559_diverse_dc7b48 --bundle 1
```

## Initial owner votes

Owner answers identify the **worse** stimulus: `1:1, 2:1, 3:2, 4:same, 5:2, 6:1, 7:2, 8:1`.

Correct decoding: R3 was preferred in every non-tie real pair (1, 2, 3, 5, 6, 7); pair 4 was `same`. Pair 8 was the byte-identical null control and was rated `1`, so the individual round remains formally invalid. An earlier scorer run incorrectly interpreted the answers as preferences; that interpretation was wrong and is superseded by this record.

## Synchronized repeat

The regenerated bundle fetches PCM16 clips into Blob URLs, so seeking works without HTTP range support. Starting the other stimulus within a pair carries the current playback position, wraps at loop boundaries, and pauses the first; starting another pair resumes that clip's own paused position. Real-browser verification loaded all 16 players and measured synchronized switching within 38 ms of the expected continuous position.

Initial answers, key, and invalid-marked score are archived under `ab/initial-votes/`. The scorer now marks any round with an unanswered or preferred null control as invalid and leaves its win tallies explicitly unqualified.

Candidate v1 was already rejected on the initial inadequate fixture. The diverse repeat determines which artifacts reproduce across material; it does not replace Rubber Band by itself.

## Synchronized repeat outcome

Owner's worse-stimulus votes were `1:1, 2:1, 3:2, 4:1 (close), 5:2 (close), 6:same, 7:2, 8:2`. Correct decoding: R3 was preferred in pairs 1, 2, 3, 4, 5, and 7; pair 6 was `same`. Thus the candidate was worse in every non-tie real pair in both rounds.

The byte-identical null control flipped from slot 1 in the initial round to slot 2 in the repeat. Each individual round is formally invalid under the null-control rule, but the opposite control choices show no stable directional preference. Real-pair outcomes are nevertheless consistent: R3 wins. Initial and synchronized answers, keys, and scores are archived separately under `ab/initial-votes/` and `ab/synchronized-votes/`; answer semantics are being changed to an explicit `worse` field to prevent another preference/worse inversion.
