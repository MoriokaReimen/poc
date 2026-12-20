---
paths:
  - "**/tests/**/*.rs"
  - "**/src/**/*.rs"
---

# Testing

Test names carry FR (functional requirement) and AC (acceptance criterion) IDs (`specs/CLAUDE.md`).

- Each feature has at least one unit test and at least one integration test.
- Unit tests check individual functions, data structures, and edge cases in isolation.
- Integration tests drive the TUI (text user interface) as a user does: send key events, then assert on the rendered screen as specified in `requirement.md` and `contract.md`.

## Integration tests (`tests/<feature-name>.rs`)
- Keep the app in the library crate (`src/lib.rs`) and `main.rs` thin, so tests can call the same event handling and drawing code as the binary.
- Render to an in-memory screen of the size the AC states, never to the real terminal.
- Assert the whole text of each screen line the AC names, at its position. Do not use `contains` when the spec gives exact text. Assert colors and styles only when the spec states them.
- Replace audio output, network and clock with fakes passed in by the test. The fakes record calls (e.g. play, pause, seek) so tests can assert on them.
- Deliver background events (download finished, playback ended) explicitly from the test. Never `sleep` to wait for them.
- Only for behavior outside the screen (command-line arguments, startup errors): run the built binary through `env!("CARGO_BIN_EXE_<bin-name>")` with `std::process::Command`, and assert the whole stdout, the whole stderr and the exit code.
- Load fixtures by absolute path: `concat!(env!("CARGO_MANIFEST_DIR"), "/specs/<feature-name>/<file>")`. The working directory of a test is not guaranteed.
- One test per AC at least. Split a test that covers more than one AC.

## Unit tests (`#[cfg(test)] mod tests`)
- Pass input as literals; no file or process I/O.
- Cover these edge cases:
  - empty input
  - only whitespace
  - no trailing newline
  - CRLF (carriage return and line feed) line endings

## Always
- Tests are deterministic: no network, audio device, real terminal, clock or random input. Temporary files go in a directory unique to the test.
- Never weaken or delete a test to make it pass. If a test contradicts the spec, report it.
- A new test must first fail for the expected reason, not a typo or wrong path.
