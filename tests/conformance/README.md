# WASI Preview 1 conformance suite

`wasi-testsuite/` holds the prebuilt `wasm32-wasip1` tests of
[WebAssembly/wasi-testsuite](https://github.com/WebAssembly/wasi-testsuite), commit
`de056c60895ff589996da758c91200cda41feebe`, under its own licence (`wasi-testsuite/LICENSE`).
Custom sections (debug information) were removed to save 90 MB; the code is unchanged.

`node --test tests/browser/conformance.test.mjs` runs every test in Chrome, in both builds.
Expected failures, with reasons, are listed in that file and in `Docs/compatibility/matrix.md`.
