# Compatibility matrix

Version 0.1.0, 2026-12-15. Levels are those of the master guide, 7.8: 0 unsupported, 1 experimental, 2 adapted, 3 source compatible, 4 artifact compatible, 5 high-fidelity parity. Both builds were tested and behave the same unless noted.

## Programs
| What | Level | Tested with | Limits |
|---|---|---|---|
| WASI Preview 1 command modules | 4 | WebAssembly/wasi-testsuite `de056c6`: **62 of 72 pass** in each build | See below |
| WASI threads | 1 in `ure-mt.html`, 0 in `ure.html` | One hand-written test program | No conformance suite run |
| uutils coreutils 0.9.0 (74 commands) | 3 | About ten commands in the browser tests; upstream's own test suite was not run | No modes, owners or links, so `chmod`, `chown` and `ln -s` are absent or fail. `date` and `ls` use today's UTC offset for all dates |
| URE shell | 1 | `crates/sh/tests` | Pipes, redirection, globs, variables, jobs, `source`. No `$(...)`, control flow, functions, subshells or here-documents; redirecting `source` does not redirect the script. Not a POSIX shell |
| WebAssembly components (WASI 0.2+) | 0 | Prototype only | Refused with an explanation |
| Native programs (ELF, PE, Mach-O) | 0, by design | | Refused with an explanation |
| Any language toolchain or package manager | 0 | | Phase 5 onwards |
| Network | 0 | | The page's security policy forbids it |

### The ten conformance tests that fail
| Tests | Reason |
|---|---|
| `nofollow_errors` `path_exists` `path_link` `path_symlink_trailing_slashes` `readlink` `symlink_create` `symlink_filestat` | Browsers cannot create or see links in a folder |
| `fd_filestat_set` `path_filestat` | Browsers report file times in milliseconds |
| `truncation_rights` | URE does not track per-directory WASI rights; it enforces path grants |

Programs not built by URE also treat a relative path that starts with the name of a top-level directory (`tmp/x`) as absolute (ADR 0001).

## Browsers
| Browser | Files in | `ure.html` from disk | `ure-mt.html` from a server |
|---|---|---|---|
| Chrome 158, Linux | Folder you choose | Works | Works |
| Firefox 161, Linux | Browser storage or memory | Works, memory only | Works, browser storage |
| Edge, Opera, Brave, Chrome on Windows and macOS | Folder expected | Not tested | Not tested |
| Safari, mobile browsers | No folder access | Not tested | Not tested |

Chrome tests use a real folder and the released files. The native folder *picker* cannot be automated, so tests drop the folder onto the page instead; both give the page the same kind of handle.

## Known limits
- About 60 programs at once (Chrome's address space); URE stops at 56.
- Files being changed are held in memory, so editing files of several gigabytes will fail.
- Modification times set by programs (`touch -d`) last for the session.
- Unsaved changes are restored after a crash only in the same browser profile and from the same address.
- A folder can be open in one tab at a time. A second browser, or the same folder opened from both a file and a server, is not detected; do not do this.
- The desktop's own apps are trusted code. Programs are limited by the permissions shown in System Monitor.
