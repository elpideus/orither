# orither-whatsapp

The helper program behind Orither's own WhatsApp client, the opt-in one (the default stays WhatsApp Web). It runs
WhatsApp as a linked device through [`whatsapp-rust`](https://crates.io/crates/whatsapp-rust) 0.9 (MIT), keeps
WhatsApp's keys in an SQLite file Orither names, and speaks lines of JSON on its standard input and output. Orither
starts it, reads it and stops it: `desktop/src-tauri/src/features/whatsapp/native/helper.rs` says what each line is.

It is a program of its own, in a Cargo workspace of its own, because its store links an SQLite that has no place in
Orither's own program, and an unofficial protocol stays out of Orither's process.

## Updating whatsapp-rust

A newer version changes the shape of the file of keys, which is the person's link: `src/login.rs` keeps a copy until
the first connection, checks that the account came through, and puts the old file back if not. Its tests open a file
made by 0.7, the version of Orither 0.6.5 (`tests/linked-0.7.db`, a made-up account), and go on with a conversation
begun there. After an update of the library, `NEWEST` there takes the new version the failing test shows.

## Where it comes from

It began as a copy of Demido Studio's `demido-whatsapp` (`core/helpers/whatsapp` in github.com/elpideus/demido-studio, at
Demido's commit `7e55877`), by the same author and under the same licence. Copied, not built from Demido's sources,
so that Orither's release builds from Orither's repository alone and a change in Demido cannot break Orither's
build. It has gone its own way since. What differs:

- its name (`orither-whatsapp`), its version (`ORITHER_VERSION` at build time, else the crate's), and the name it
  gives itself on the phone's list of linked devices ("Orither");
- no calls: Demido's `calls.rs` and whatsapp-rust's `voip-mlow` are left out until Orither's client has calls;
- whatsapp-rust 0.9, and what it says of read chats, both ids of a person, albums and messages that waited
  (`heard.rs`), which Orither's client counts and announces by;
- the care for the link through an update (`login.rs`).

To take in a later change of Demido's, read it and carry over what Orither wants.

## The guard

For tries on a real account, `src/guard.rs` refuses whatever reaches anybody but the chats on a list, or changes the
account. `ORITHER_WHATSAPP_ONLY_TO=<file>` turns it on, with one chat's id a line; a list that is missing or empty
allows nothing. The helper then says `{"event":"guard","allowed":[…]}` first, and `--guarded` says only that and ends (3
without a guard). A new order needs a decision in `reach` there, or the helper does not build. See
[docs/testing.md](../../docs/testing.md#a-try-on-a-real-whatsapp-account).

## Building

```bash
cargo build --manifest-path helpers/whatsapp/Cargo.toml
```

A development build of Orither finds it in `helpers/whatsapp/target/debug` or `target/release`. A release carries it
as a Tauri sidecar beside `orither` (`desktop/src-tauri/sidecar.conf.json`), built by `.github/workflows/release.yml`
with the release's version stamped in.
