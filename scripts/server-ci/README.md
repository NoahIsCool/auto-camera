# Server checks

The poller that tests this repository on the project's server
(docs/testing.md).
It pulls; it never takes jobs from GitHub, and it runs only the head of
`main` and of open pull requests whose branch is in this repository.

Install (user level, no sudo):

```sh
mkdir -p ~/repos/ac-ci/gates ~/repos/ac-ci/nightly
cp scripts/server-ci/ac-ci.py ~/repos/ac-ci/
cp scripts/server-ci/release-demo.sh ~/repos/ac-ci/gates/
cp scripts/server-ci/nightly/* ~/repos/ac-ci/nightly/
cp scripts/server-ci/systemd/* ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now ac-ci.timer ac-ci-nightly.timer
```

It needs rustup toolchains 1.97.0 (with clippy, rustfmt, llvm-tools and
the aarch64-apple-darwin target), 1.92 and nightly; cargo-deny,
cargo-llvm-cov, cargo-mutants and cargo-fuzz; uv (for Ruff); a static
ffmpeg under `~/.local/opt/ffmpeg-8.1`; and for the window test Xvfb and
xdotool unpacked under `~/.local/opt/xvfb/usr` (`apt-get download xvfb
xserver-common xdotool libxdo3`, then `dpkg -x` each).

See, stop and ask:

```sh
systemctl --user list-timers 'ac-ci*'
journalctl --user -u ac-ci.service -n 50
systemctl --user disable --now ac-ci.timer ac-ci-nightly.timer   # stop it
python3 -B ~/repos/ac-ci/ac-ci.py list              # the last verdicts
python3 -B ~/repos/ac-ci/ac-ci.py verdict <sha>     # one commit
python3 -B ~/repos/ac-ci/ac-ci.py run <sha> [label] # test one commit now
```

The runs are niced, best-effort I/O at the lowest priority, held to eight
cores and 14 GB, and every process a run starts is stopped with it.
