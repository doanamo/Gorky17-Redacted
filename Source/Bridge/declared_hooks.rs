// The hooked functions, read from the bridge's declarations: each `#[game_function(...)]` with a
// `hook = replace` or `hook = entry` argument (Source/Bridge/macros/src/lib.rs has the format).
// One scanner for both readers: the bridge's build script (build.rs: the startup check and the
// names it logs) and the recompiler (Tools/Recompiler: the calls it writes at their starts).
// Plain std, no crate: both include this file.

/// One hooked function: its address, `replace` (or `entry`), its declared name.
pub struct DeclaredHook {
    pub address: u32,
    pub replace: bool,
    pub name: String,
}

/// The hooks declared in the bridge's area modules in `src` (Source/Bridge/src; not tests.rs,
/// whose functions are stand-ins), sorted by address; Err names a declaration it can't read.
pub fn declared_hooks(src: &std::path::Path) -> Result<Vec<DeclaredHook>, String> {
    let mut files: Vec<_> = std::fs::read_dir(src)
        .map_err(|e| format!("{}: {e}", src.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "rs") && p.file_stem().is_some_and(|s| s != "tests"))
        .collect();
    files.sort();
    let mut hooks = Vec::new();
    for path in files {
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut lines = text.lines().enumerate();
        while let Some((n, line)) = lines.next() {
            let Some(args) = line.strip_prefix("#[game_function(").and_then(|l| l.strip_suffix(")]")) else { continue };
            let where_ = || format!("{}:{}", path.display(), n + 1);
            let args: Vec<&str> = args.split(',').map(str::trim).collect();
            let replace = match args.get(3).map(|a| a.split('=').map(str::trim).collect::<Vec<_>>()) {
                None => continue,
                Some(kv) if kv == ["hook", "replace"] => true,
                Some(kv) if kv == ["hook", "entry"] => false,
                Some(_) => return Err(format!("{}: expected `hook = replace` or `hook = entry`", where_())),
            };
            let address = u32::from_str_radix(&args[0].trim_start_matches("0x").replace('_', ""), 16)
                .map_err(|_| format!("{}: bad address {}", where_(), args[0]))?;
            let name = lines
                .next()
                .and_then(|(_, l)| l.strip_prefix("pub fn "))
                .and_then(|l| l.split('(').next())
                .ok_or_else(|| format!("{}: no `pub fn NAME(` after the attribute", where_()))?;
            hooks.push(DeclaredHook { address, replace, name: name.to_string() });
        }
    }
    hooks.sort_by_key(|h| h.address);
    if let Some(w) = hooks.windows(2).find(|w| w[0].address == w[1].address) {
        return Err(format!("{:#010x} is declared twice as hooked ({}, {})", w[0].address, w[0].name, w[1].name));
    }
    Ok(hooks)
}
