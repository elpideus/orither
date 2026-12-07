# orither-whatsapp

The helper program behind Orither's own WhatsApp client, the opt-in one (the default stays WhatsApp Web). It runs
WhatsApp as a linked device through [`whatsapp-rust`](https://crates.io/crates/whatsapp-rust) 0.7 (MIT), keeps
WhatsApp's keys in an SQLite file Orither names, and speaks lines of JSON on its standard input and output. Orither
starts it, reads it and stops it: `desktop/src-tauri/src/features/whatsapp/native/helper.rs` says what each line is.

It is a program of its own, in a Cargo workspace of its own, because its store links an SQLite that has no place in
Orither's own program, and an unofficial protocol stays out of Orither's process.

## Where it comes from

A copy of Demido Studio's `demido-whatsapp` (`core/helpers/whatsapp` in github.com/elpideus/demido-studio, at
Demido's commit `7e55877`), by the same author and under the same licence. Copied, not built from Demido's sources,
so that Orither's release builds from Orither's repository alone and a change in Demido cannot break Orither's
build. What differs:

- its name (`orither-whatsapp`), its version (`ORITHER_VERSION` at build time, else the crate's), and the name it
  gives itself on the phone's list of linked devices ("Orither");
- no calls: Demido's `calls.rs` and whatsapp-rust's `voip-mlow` are left out until Orither's client has calls;
- a few words in its messages.

To take in a later change of Demido's, compare `src/` with Demido's `core/helpers/whatsapp/src/` and carry over
what Orither wants, keeping the differences above.

## Building

```bash
cargo build --manifest-path helpers/whatsapp/Cargo.toml
```

A development build of Orither finds it in `helpers/whatsapp/target/debug` or `target/release`. A release carries it
as a Tauri sidecar beside `orither` (`desktop/src-tauri/sidecar.conf.json`), built by `.github/workflows/release.yml`
with the release's version stamped in.
