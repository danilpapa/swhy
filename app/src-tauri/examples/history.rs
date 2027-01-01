//! Produce the same payload as the desktop commands for app/ui/smoke.mjs.
use std::path::Path;

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let [_, path, line] = args.as_slice() else {
        return Err("usage: history <path> <line>".into());
    };
    let line = line.parse().map_err(|_| "invalid line number")?;
    let snapshot = swhy_app::snapshot(Path::new(path), line)?;
    serde_json::to_writer(std::io::stdout(), &snapshot).map_err(|e| e.to_string())
}
