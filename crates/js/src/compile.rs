//! From TypeScript and JSX to JavaScript, and telling ES modules from CommonJS.
use oxc::{allocator::Allocator, codegen::{Codegen, CodegenOptions}, parser::Parser, semantic::SemanticBuilder, span::SourceType, transformer::{TransformOptions, Transformer}};
use oxc_sourcemap::SourceMap;
use std::path::Path;

pub struct Compiled { pub code: String, pub esm: bool, pub map: Option<SourceMap<'static>> }
fn extension(path: &str) -> &str { Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("") }

/// What package.json says about files whose name does not tell: Some(true) for ES modules.
fn package_type(path: &str) -> Option<bool> {
    for dir in Path::new(path).ancestors().skip(1) {
        if dir.ends_with("node_modules") { return None; }
        let Ok(text) = std::fs::read(dir.join("package.json")) else { continue };
        let json: serde_json::Value = serde_json::from_slice(&text).ok()?;
        return match json["type"].as_str() { Some("module") => Some(true), Some("commonjs") => Some(false), _ => None };
    }
    None
}
/// Types are removed, not checked. `in_package`: package.json decides about the kind of module, if the name does not.
pub fn compile(path: &str, source: String, in_package: bool) -> Result<Compiled, String> {
    let ext = extension(path);
    let source = match source.strip_prefix('\u{feff}') { Some(s) => s.into(), None => source };
    // A `#!` line stays a line, so that positions are right.
    let source = if source.starts_with("#!") { format!("//{source}") } else { source };
    let typed = matches!(ext, "ts" | "mts" | "cts" | "tsx" | "jsx");
    let known = match ext { "mjs" | "mts" => Some(true), "cjs" | "cts" => Some(false), _ if in_package => package_type(path), _ => None };
    if !typed && let Some(esm) = known { return Ok(Compiled { code: source, esm, map: None }); }
    let a = Allocator::default();
    let kind = SourceType::from_path(path).unwrap_or_default().with_unambiguous(true);
    let parsed = Parser::new(&a, &source, kind).parse();
    let esm = known.unwrap_or(parsed.module_record.has_module_syntax);
    // QuickJS reports mistakes in plain JavaScript itself.
    if !typed { return Ok(Compiled { code: source, esm, map: None }); }
    let explain = |errors: &[oxc::diagnostics::OxcDiagnostic]| errors.iter().map(|e| {
        let at = e.labels.first().map_or(0, |l| l.offset() as usize).min(source.len());
        let before = &source[..source.floor_char_boundary(at)];
        format!("{path}:{}:{}: {}", before.matches('\n').count() + 1, before.rsplit('\n').next().unwrap_or("").chars().count() + 1, e.message)
    }).collect::<Vec<_>>().join("\n");
    if !parsed.diagnostics.is_empty() { return Err(explain(&parsed.diagnostics)); }
    let mut program = parsed.program;
    let scoping = SemanticBuilder::new().with_enum_eval(true).build(&program).semantic.into_scoping();
    let done = Transformer::new(&a, Path::new(path), &TransformOptions::default()).build_with_scoping(scoping, &mut program);
    if !done.diagnostics.is_empty() { return Err(explain(&done.diagnostics)); }
    let out = Codegen::new().with_options(CodegenOptions { source_map_path: Some(path.into()), ..CodegenOptions::default() }).build(&program);
    Ok(Compiled { code: out.code, esm, map: out.map.map(SourceMap::into_owned) })
}
