# Handoff (temporary)

Updated 2026-12-22. Read `CLAUDE.md` first. The camera, CoreAudio timestamp
and drift-correction fixes of the 2026-11-01 handoff are merged, and their
physical-board validation remains open. Delete this temporary file when its
information has been absorbed into the normal project records.

## Production pass, 2026-12-21 and 22

Branch `claude/project-thread-ihvhfg`, one pull request against `main`
([#39](https://github.com/NoahIsCool/auto-camera/pull/39)). It contains the
source picker (PR #37) and the stage detection fixes (PR #38) and builds on
them. Everything below was built and tested in the cloud on Linux with
ffmpeg 6.1 and stand-in detectors. On 2026-12-22 the head of that morning
(`e2c2df7`) was also built, tested and run on Noah's Mac with OWLv2 on
CoreML and the two stage clips; see "Mac run" below for what that found and
what was changed since. **Still not run anywhere: a camera, the window (the
Mac's screen was locked), a real ingest, and footage of someone walking
onto the empty real stage.**

What it changes, by what the operator sees:

- **People who walk on are followed.** A detector's answer is up to three
  seconds old. The tracker now remembers the frames since and walks a new
  subject through them, instead of looking for it where it stood when the
  detector looked. Subjects survive two missed detector passes at any
  cadence, so cameras sharing one model need no tuning. The subject store
  admits, re-identifies and displaces by rules that hold with twelve
  subjects, objects, groups and hidden subjects.
- **Small and far-away subjects.** OWLv2 can also look at magnified tiles
  of the picture ("Look closer for small or far-away subjects (slower)" in
  Settings, on for a new studio). A pass is then about three looks.
- **Settings in the window.** Sound input, detector and output are set in
  Settings…, sources in Sources…; both keep the operator's prompts and
  typed text across the restart, refuse while the output is live, and put
  the studio file back when a change does not start.
- **The window always opens.** A studio that cannot be read or started
  opens on a card with the reason and the ways out. The app finds its
  studio from any folder, and a plain launch opens the saved show.
- **The output looks after itself.** ffmpeg that dies mid-show is started
  again with a backoff; a recording drive that fails or hangs does not
  take the stream with it; an existing recording is never overwritten; a
  silent ingest is given up after five seconds; the stream key is hidden
  wherever it could be printed.
- **Alarms that say what to do.** No detector results, a slow detector, a
  stopped engine, a failed recording and an output restart each say so in
  plain words.
- **Quitting cannot hang or lose the recording.** Every join has a limit,
  the recording is finished before anything that can hang, Cmd-Q asks
  during a show, and the window says "Closing Auto Camera…" while it
  waits.

### Mac run, 2026-12-22

Run headless on `e2c2df7` in a worktree under `scratch/pr39` of the Mac
checkout, with `.runtime/showcase/{sermon,band}/wide.mp4` read from the old
prototype folder. The report and the per-run traces are on the Mac in
`scratch/mac-checks-pr39.md` and `scratch/pr39-run/`.

- The manual gates pass with the Mac's ffmpeg 7.1, apart from two tests in
  `ac-output/tests/recording.rs` that assumed `ulimit -f` counts 512-byte
  blocks in every shell (bash counts 1024). The tests now measure the
  block (2,535 of 2,537 tests passed before that fix).
- OWLv2 on CoreML takes about 0.19 s a look, and no frame was late.
  "a guitar" and "a microphone" get boxes of their own.
- **Found: subjects were replaced about once a second.** On the sermon clip
  58 detector passes created 63 subjects and retired 51 (the band clip: 25
  and 13). Four prompts shared the twelve slots, three each, and the stage
  has more guitars and microphones than that. The scores were steady (a
  median change of under 0.01 from pass to pass), so it was not noise. The
  chain, read from the store's events:
  1. The speaker's hand-held microphone is about 10 px wide, too small for
     the fast tracker to start on, so nothing moved its subject. Each pass
     found it somewhere new, admitted it again in the slot of the weakest
     microphone on a stand, and left the old box on nothing until it was
     lost five seconds later.
  2. When such a box was lost, its slot went to the first prompt in name
     order with something waiting, the fourth guitar. "A microphone" then
     took a slot back by fair share from a guitar that had done nothing,
     and that guitar took it back a second later: two guitar subjects per
     lost microphone.

Changed since, in two rounds, all in `ac-subjects` (the reasons are in the
module docs of `associate`, `associate/admit`, `associate/reidentify`,
`associate/bystanders` and `scores`).

The first round (`b5149b0`):

- A subject without a tracker that a pass did not find goes with the
  detection that turned up near by, as far as someone carrying it walks.
- A newcomer must beat the best score a subject had in the last ten
  seconds (`score_memory`), not its newest: one poor look costs nothing.
- A newcomer entitled to a slot takes the one of a box on nothing first.
- A thing that already stood there without a subject (the eighth
  microphone stand) is never taken for a subject that moved.
- A lost subject's slot went back to its own prompt first, and a subject
  that one look admitted, without a tracker, was retired by the next pass
  that did not find it (both reworked in the second round).

The same runs again on the Mac, on `b5149b0`. Subjects created and retired
in the minute of each clip:

| Run | `e2c2df7` | `b5149b0` |
| --- | --- | --- |
| Sermon, Look closer on | 63 and 51 | 21 and 9 |
| Sermon, Look closer off | 53 and 41 | 34 and 22 |
| Sermon, 16 slots | 56 and 40 | 41 and 25 |
| Band, Look closer on | 25 and 13 | 29 and 17 |
| Band, Look closer off | 19 and 7 | 22 and 10 |

The hand-held microphone had 15 subjects in the minute before and 2 after,
all 2,592 tests passed on the Mac, and a look still took 0.19 s. So the
chain above was gone, and the band clip was no better. The events of those
runs showed two more causes:

3. On the band clip "a guitar" also found two faint boxes, each for one to
   three looks at a time. Each time one turned up it took a slot from
   "a person" by fair share, held it for the few seconds a subject is kept
   without being found, and lost it to one of the people waiting.
4. On the sermon clip a subject that was lost for a moment (a guitar on
   its stand while the speaker walked past it, the speaker missed for a
   few looks) gave its slot to something that had stood by, and took it
   back by its better score when it was found again: two subjects made
   and two retired for one walk past a guitar.

The second round (the head of the branch):

- **Another prompt's slot is only for a thing that has been there**: found
  by three looks running (`STEADY_LOOKS`), where it stands or as it walks.
  A candidate of the subject's own prompt still needs only the better
  score, and room or a free slot is still taken at once.
- **A lost subject is expected back** for `reidentify_s` (four seconds):
  its slot goes only to what may be its own thing (of its prompt and size,
  and not something that stood by while it was found), and still counts
  for its prompt.
- **One look is not a subject, but not nothing either.** A subject that
  one look admitted, without a tracker, is lost by the next pass that
  does not find it. Its slot is free at once, and it is retired after
  those four seconds (`RetireReason::Unconfirmed`) unless it is found
  again where it was, as the same subject.

The price of the first of these: someone who walks onto a stage whose
slots are all held by *other prompts'* things gets their subject with the
third look that finds them, two seconds after the first at one look a
second. Whether two looks would do is to be measured on the Mac. Left as
it is, and written down in `associate/reidentify.rs` under "Limits": a
microphone in a hand that passes one on a stand at the same height can
trade subjects with it, because position is all the store has.

Checked in the cloud: every rule switched off in turn fails a test (118
single changes), the measured stage is rebuilt in
`associate/tests/crowded.rs`, and a batch of 300 boxes costs about a
millisecond in a release build. **The run on the Mac with the head is the
proof that counts and is still to come.** Reasoned, not tuned on footage:
the narrowest bearer (2% of the frame's width) and a hand's lift (8% of
its height) in `associate/reidentify.rs`, and the three looks. Seen once
and not looked into: "a person playing drums" matched nobody in one pass
of the band clip with Look closer on.

A second independent review, of this second round, found no crash and
nothing that the round made worse, and these gaps, **open in this commit
and next to be fixed**. They show on a stage where small things without
a tracker are found by fewer than about four looks in five; with
everything found at that rate or better it measured no churn at all.

- A better-scoring thing of the same prompt that is found on every other
  look takes the weakest subject's slot on one look, loses it on the next
  (one look is not a subject), and the two trade the slot for good.
- A thing standing by that the detector finds only now and then is
  forgotten after `lost_after_untracked` (3 s; 6 s in a studio) and is
  then new again: the subject next to it can hop onto it, and it can
  take a slot kept for a lost subject.
- A thing left over on its way (a microphone out of reach for one look)
  stays in the memory and bars the same thing from its own subject at
  that spot.
- One look that misses a walk-on starts the count of three again.
- A score outside 0 to 1 is trusted.

The tests that reproduce them come into the repository with the fixes.

To check on the Mac before a show:

1. Done on `e2c2df7` (above); run again on the head: the manual gates
   below, with the Mac's ffmpeg 7.1.
2. The real-stage footage with OWLv2: a person walking onto an empty stage
   is framed and followed (no such footage was at hand on 2026-12-22);
   "a guitar" and "the lectern" get boxes; with "Look closer" ticked, read
   the time per look in the source's status line (`detect 850 ms`). A look
   of 2.25 s or more raises the slow-detector warning, and a result older
   than 3 s is dropped (`too old` in the same line): untick the switch
   then.
3. Settings…: the audio inputs macOS lists, the detector choice, the
   output form. Sources…: cameras. Each restart keeps the prompts.
4. Output to the real ingest: kill the encoder during a show
   (`pkill -f 'ffmpeg.*-f tee'`, which leaves the cameras' ffmpeg alone)
   and watch it start again; unplug the recording drive and watch the
   stream stay up; VideoToolbox as the encoder; `caffeinate` held.
5. Cmd-Q and Cmd-W during a show ask first; the closing notice shows; the
   launcher opens the same studio from the Finder and the Dock.
6. Keyboard shot switching (`1` to `9`, Space, Enter), never confirmed.
7. The two-hour soak of the production bar.

Not done in this pass:

- The tracker can still jump from a low-contrast subject (a shadow) onto a
  nearby performer when the stage light drops. A contrast check needs the
  footage to tune; the detector's vouching drops such a subject within a
  few passes meanwhile.
- Draft PR #6 is not merged. The round-3 finding it left open in the
  framing (a person cut at the knees pinning Medium and Medium close at
  the zoom ceiling) is fixed here on current `main`; its tracker contrast
  check and its bottom-cut framing were not brought over.
- Detector workers that hang are still stopped one after the other, five
  seconds each. The recording is finished first, so only the quit is slow.

## Project and standing rules

- Work in `/Users/nover/repos/auto-camera` on Noah's Apple Silicon Mac.
  Never modify the old prototype at `/Users/nover/Documents/ChatGPT/Auto camera`.
- The external specification is `research/lay-of-the-land.md`; architecture
  decisions are in `docs/adr/`. The [README](README.md) describes the product.
- GitHub Actions was unavailable for weeks because of billing and ran
  again on PR #39 (2026-12-22). A green run is welcome and not the gate:
  do not rerun Actions, set up a runner, or repeatedly comment about CI.
- Run the manual gates below on the exact PR head before merging, with a
  merge commit. Never force-push or rewrite branch history.
- Leave no app, ffmpeg, sidecar or test processes running.
- Noah's unrelated `platonic` computation takes priority. Do not pause or
  otherwise change it to make timing checks pass.

## Software changes

- [Camera PR #32](https://github.com/NoahIsCool/auto-camera/pull/32) releases
  every completed rawvideo frame promptly. FIFO test writers can stop during
  open or write. Decoder reaping retains ownership until the child exits;
  log-session locks are explicitly released after the buffered writer closes.
- [CoreAudio PR #29](https://github.com/NoahIsCool/auto-camera/pull/29) selects
  device inputs by exact UID, reconnects without substituting another
  microphone, and reports rate mismatches and discontinuities. The Stamper
  now uses a robust recent phase reference and prior-noise thresholds. It
  preserves noisy real rewinds, avoids cumulative movement from jitter and
  ramps, and treats split first callbacks correctly.
- [Drift PR #30](https://github.com/NoahIsCool/auto-camera/pull/30) corrects
  independent device clocks and protects a confirmed step's level while its
  fit settles, including returning excursions and variable blocks crossing
  that interval. It includes the current late-tick pacing fixes and the
  completed end-to-end scenario battery.
- The engine's phase lock now compares consecutive, timely reference reads.
  After an engine stall, it resumes on its original tick grid. The 30 fps
  regression covers both skipped ticks and a burst of catch-up ticks.

The implementation and regression commits include `bbdf1c9` (camera release
and shutdown ownership), `0564dfa` (Stamper), `4171104` plus `d5c7557` (drift
guard), and `4c4f0cc` plus `e453e31` (battery). The PR bodies record final
integration validation and the remaining board checks.

The full release battery passes 12,030 identifiable scenarios and 24 separate
startup-ambiguity policy cases. The latter have identical observable inputs
for competing histories and are not exact-loss reconstructions. Assertions
also measure raw PTS movement, final audio displacement and net inserted/cut
frames independently of the stamped timeline. Baselines were run against both
older Stamper implementations; neither passed the full battery.

Reproduce the wide battery:

```sh
AC_STAMPER_SWEEP=full cargo test --locked --release -p ac-engine --lib battery -- --nocapture
```

Changed-module branch coverage measured separately: Stamper timing 59/60,
excursion 14/14 and anchor 13/14; drift estimator 45/48 and epoch 29/32.
These are module results, not full-project coverage. Verus was unavailable;
no formal verification is claimed. Native CoreAudio compilation and synthetic
recording checks do not establish physical-board behavior.

## Manual gates

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
ORT_SKIP_DOWNLOAD=1 cargo clippy --locked --workspace --features auto-camera/onnx --all-targets -- -D warnings
cargo clippy --locked --target aarch64-apple-darwin --workspace --features auto-camera/coreaudio,ac-sources/coreaudio-hw --all-targets -- -D warnings
AC_REQUIRE_FFMPEG=1 cargo test --locked --workspace
cargo +1.92 check --locked --workspace --all-targets
python3 -B scripts/module_size.py
python3 -B scripts/licence_manifest.py
python3 -B -m unittest discover -s scripts -p "test_*.py"
```

When sidecar files change, also run their unit tests and Ruff checks. Known
load-sensitive tests include the restarted-receiver stream test, real-time
loudness test and camera alignment checks. Investigate an idle rerun and an
unchanged-main comparison before declaring a regression; do not weaken their
assertions to accommodate contention.

## Roadmap record

Keep roadmap information in this file, as Noah requested on 2026-10-30.
The original private roadmap is the
[Claude artifact](https://claude.ai/artifact/V6Cx7mh64gG6AvphP6aecs).
Its contents and current row statuses could not be read: it required sign-in
and a CAPTCHA. After the verified merges, Noah explicitly said **"Leave the
roadmap for later."** We did not edit the external artifact; its update is
deferred. The local statuses below record completed software, not a claim
that the Claude rows were updated or physical hardware was validated.

| Package | Local software status | Merged work | Remaining validation |
|---|---|---|---|
| A6 — CoreAudio board input | Done | [PR #29](https://github.com/NoahIsCool/auto-camera/pull/29), gated head `fbdd18b`, merge `feea725` | Board UID/channel/rate listing; physical capture; unchanged sample rate; readiness; unplug/replug without default-microphone substitution. |
| A5 — Audio clock-drift correction | Done | [PR #30](https://github.com/NoahIsCool/auto-camera/pull/30), gated head `d4a34ea`, merge `db4658a` | Hour-long clap/alignment check within 20 ms; correction/reset/step telemetry; reconnect recovery; rate-change warning and output restart. |

Camera capture and shutdown fixes also merged in
[PR #32](https://github.com/NoahIsCool/auto-camera/pull/32), gated head
`bbdf1c9`, merge `1152553`. Final integrated `main` at `db4658a` has the same
source tree as the gated A5 head: all required manual gates passed, with
1,964 Rust tests/doc-tests, 42 script tests, the 12,030 identifiable scenarios
and 24 separate ambiguity-policy cases above. Native CoreAudio builds and
synthetic recording smoke tests passed; the final recording had zero drops.
The PR checklists retain the exact physical-board commands and acceptance
steps. Detailed local evidence is in
`scratch/handoff-2026-10-30/RESULTS.md` (ignored scratch, not tracked in Git).

When the external update is resumed, A6 and A5 should be marked Done for the
merged software while retaining the outstanding hardware checks. No other
roadmap package statuses were read or inferred. The known follow-ups and
decisions waiting on Noah remain listed below.

## Next work

1. Noah: the Mac checks of the production pass above, then merge its pull
   request.
2. Noah: complete #29's physical-board checklist, then #30's hour-long A/V
   alignment, reconnect and sample-rate-change checks.
3. Keep the local roadmap record above current. Leave the external Claude
   update deferred until Noah resumes it.
4. Close draft PR #6 once the footage run shows its remaining finding (the
   light-drop jump) fixed or not worth fixing. Its checklist remains
   `git show origin/notes/mac-checks:mac-checks.md`.

## Known follow-ups

- After a fresh source restart, pacer recovery can cut a late tick's audio,
  leaving it early by up to about 80 ms.
- Strict rustdoc still fails on pre-existing links to private items in
  ac-core prompt and ac-engine core/show; capture/inventory links were also
  recorded in the original handoff. Public and private-item documentation
  builds with warnings denied need cleanup.
- Measure `-thread_type slice` throughput on the Mac's ffmpeg; the older
  ffmpeg 6.1 measurement showed a 4K throughput cost of about 20%.
- Timestamp classification remains heuristic. Events inside the learned
  noise envelope and indistinguishable startup histories cannot always be
  recovered exactly.

Still waiting on Noah: evaluation footage, cameras/streaming platform/priority
subjects, ADR 0003's open framing and zoom decisions, and a spec amendment
before raw multitrack audio work.
