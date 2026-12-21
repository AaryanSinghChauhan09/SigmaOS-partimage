# SigmaOS-partimage

Writes a self-describing image file: a fixed header (magic, source size, MD5 digest of the payload) followed by the raw bytes. Restore verifies the digest before writing, and `verify` re-checks an image against a device without modifying it

## Overview

`SigmaOS-partimage` — Writes a self-describing image file: a fixed header (magic, source size, MD5 digest of the payload) followed by the raw bytes. Restore verifies the digest before writing, and `verify` re-checks an image against a device without modifying it. It follows the fleet-wide
engineering principles: single responsibility, fail-fast errors, secure
defaults, AAA-tested code, and SigmaOS identity only.

## Component Contract

See `COMPONENT.toml` for the machine-readable contract (`provides`,
`depends_on`, maturity). See `AGENTS.md` for agent/contributor rules.

## See Also

- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet connector and registry
