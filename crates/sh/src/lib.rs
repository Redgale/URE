//! The URE shell. Supported: quoting, variables, `~`, globs, pipelines, redirection, `&&` `||` `;` `&`, comments, scripts.
//! Not supported yet, and reported as errors: command substitution, subshells, control flow (`if`, `for`, `while`), functions.
pub mod builtins;
pub mod edit;
pub mod expand;
pub mod parse;
pub mod shell;
