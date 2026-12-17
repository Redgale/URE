//! URE in the browser. One module, several roles: `start_desktop` in the page, `start_kernel` in the kernel worker.
//! A third one for the first start: `place_packages`, in a worker that ends afterwards.
mod archive;
mod builtin;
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
