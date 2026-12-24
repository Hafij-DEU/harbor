# Ferry

Encrypted sending between nearby devices. `rf-nearby` is a third-party library,
MIT, copyright (c) 2026 Özer Güzel; its licence (`rf-nearby/LICENSE`) ships in the app under
Settings > About. Only its `Cargo.toml` and some comments were changed. The protocol is in `rf-nearby/PROTOCOL.md`; keep it as it is, or other
devices stop understanding this one.

`./build.sh` makes `app/src/main/jniLibs/*/libharborferry.so`; the result is not in
this repository, so run it once before Gradle and again after a change.
`cargo test` checks it on the PC.
