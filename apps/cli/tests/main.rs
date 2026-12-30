// A child process holds every open file of this program until it executes, another test's `store.lock`
// included: a file whose tests start one is a program of its own, in Cargo.toml and BUILD.bazel.
mod carried;
mod cite;
mod config;
mod digest;
mod forget;
mod keeping;
mod layout;
mod note_line;
mod notes;
mod page;
mod read;
mod readback;
mod readers;
mod reindex;
mod release;
mod remember;
mod runner;
mod sandbox;
mod scratch;
mod scripted;
mod sessions;
mod setup;
mod stores;
mod summaries;
mod tag;
mod terminal;
