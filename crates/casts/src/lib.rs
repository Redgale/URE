//! Calls through function pointers whose type is not the function's (URE's ADR 0027 and 0044).
//!
//! C code often calls a function through a pointer of another type: GLib stores `void f(Self *)` as a `GInstanceInitFunc`, which it
//! calls with two arguments, and an X server passes `NoopDDA` for whatever it does not need. Native code ignores the extra arguments;
//! WebAssembly's `call_indirect` checks the type and traps. Here such a call goes to a function that looks at what is in the table and
//! calls it as it is: with the same arguments if its type is the call's, which is the usual case; otherwise with fewer of them, or
//! more (zeros), or a result dropped or made zero, as a native call would. What fits none of these traps as before.
mod fork;
mod library;
mod program;
mod spill;

pub use library::forgive as library;
pub use program::{forgive as program, forgive_but as program_but, forgive_only as program_only, without_names};

pub use fork::forkable;
pub use spill::spill;

use wasm_encoder::ValType;
pub(crate) type Signature = (Vec<ValType>, Vec<ValType>);
pub type Error = Box<dyn std::error::Error>;

/// What a call of this type may find instead, in order: fewer arguments first, as C programs pass extra ones far more often.
pub(crate) fn instead(params: &[ValType], results: &[ValType]) -> Vec<Signature> {
    let mut ways = vec![];
    for n in (0..params.len()).rev() { ways.push((params[..n].to_vec(), results.to_vec())); }
    for extra in 1..=2 { ways.push(([params, &vec![ValType::I32; extra]].concat(), results.to_vec())); }
    for n in (0..=params.len()).rev() {
        if results.is_empty() { for r in [ValType::I32, ValType::I64, ValType::F32, ValType::F64] { ways.push((params[..n].to_vec(), vec![r])); } }
        else { ways.push((params[..n].to_vec(), vec![])); }
    }
    ways
}
