# Security policy

## Reporting a vulnerability

Report a vulnerability in private: open this repository's Security tab and choose "Report a vulnerability". Do not open a public issue for it.

Say what you found, which bilbo it is (`bilbo --version`) and on which platform, and how to reproduce it. The answer comes in the same private thread.

## Supported versions

Fixes go into the latest release. Earlier releases get none.

## Scope

In scope: the `bilbo` program (`apps/`, `libs/`), its plugins (`plugins/`), its Nix module and its release artifacts.

`evals/` holds research harnesses, not parts of bilbo. They run on the machine of whoever runs an eval, and their containers publish no port. The dependency locks of the arms (`evals/retrieval/arms/`) are frozen with the stores they built: an advisory in one of them is triaged as that arm's alert and is not a vulnerability of bilbo.
