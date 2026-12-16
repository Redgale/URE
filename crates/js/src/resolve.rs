//! Finding modules the way Node does, plus TypeScript files and extensions that may be left out.
use oxc_resolver::{ResolveError, ResolveOptions, Resolver};

pub struct Finder { import: Resolver, require: Resolver }
impl Default for Finder {
    fn default() -> Finder {
        let strings = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let options = |kind: &str| ResolveOptions {
            condition_names: strings(&["node", kind, "module-sync", "default"]),
            extensions: strings(&[".js", ".json", ".ts", ".tsx", ".jsx", ".mjs", ".cjs", ".mts", ".cts"]),
            // TypeScript sources name the file that a compiler would produce.
            extension_alias: vec![(".js".into(), strings(&[".js", ".ts", ".tsx"])), (".mjs".into(), strings(&[".mjs", ".mts"])), (".cjs".into(), strings(&[".cjs", ".cts"]))],
            main_fields: strings(&["main"]),
            ..ResolveOptions::default()
        };
        Finder { import: Resolver::new(options("import")), require: Resolver::new(options("require")) }
    }
}
impl Finder {
    /// The file's path, or Node's error code and a message.
    pub fn find(&self, spec: &str, dir: &str, require: bool) -> Result<String, (&'static str, String)> {
        let r = if require { &self.require } else { &self.import };
        // Files may have appeared since it looked the last time.
        let found = r.resolve(dir, spec).or_else(|_| { r.clear_cache(); r.resolve(dir, spec) });
        found.map(|f| f.path().to_string_lossy().into_owned()).map_err(|e| match e {
            ResolveError::PackagePathNotExported { .. } => ("ERR_PACKAGE_PATH_NOT_EXPORTED", format!("{e}")),
            _ if require => ("MODULE_NOT_FOUND", format!("Cannot find module '{spec}'")),
            _ if spec.starts_with(['.', '/']) => ("ERR_MODULE_NOT_FOUND", format!("Cannot find module '{spec}' imported from {dir}")),
            _ => ("ERR_MODULE_NOT_FOUND", format!("Cannot find package '{spec}' imported from {dir}")),
        })
    }
}
