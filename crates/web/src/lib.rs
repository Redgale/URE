//! URE in the browser. One module, two roles: `start_desktop` in the page, `start_kernel` in the kernel worker.
mod archive;
mod client;
mod desktop;
mod dom;
mod host;
mod idb;
mod js;
mod proto;
mod storage;
#[cfg(feature = "testing")]
mod testing;
