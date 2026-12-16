//! The URE shell: the POSIX shell language with line editing, jobs and `confine`. There is no `fork`, so subshells run inside
//! the shell with their changes undone afterwards, and shell code beside other programs runs in another `sh` (ADR 0009).
pub mod arith;
pub mod builtins;
pub mod edit;
pub mod expand;
pub mod parse;
pub mod shell;
pub mod test;
