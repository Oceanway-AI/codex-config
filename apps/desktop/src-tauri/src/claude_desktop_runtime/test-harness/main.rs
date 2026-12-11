use oceanway_claude_runtime_tests::{plan_from_asar, plan_from_manifest, ensure, MIRROR};
use std::{path::Path, sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering}}};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 { eprintln!("prepare-runtime APP.ASAR_OR_PIN.JSON PLATFORM ISOLATED_USER_DATA"); std::process::exit(2); }
    let result = async {
        let source = Path::new(&args[1]);
        let plan = if source.extension().is_some_and(|ext| ext == "json") {
            let bytes = std::fs::read(source).map_err(|e| e.to_string())?;
            let pin = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            plan_from_manifest(&pin, &args[2], Path::new(&args[3]))?
        } else { plan_from_asar(source, &args[2], Path::new(&args[3]))? };
        eprintln!("{}", serde_json::to_string(&plan).unwrap());
        let last_mb = AtomicU64::new(u64::MAX);
        ensure(plan, MIRROR, Arc::new(AtomicBool::new(false)), |p| {
            let mb = p.downloaded / (10 * 1048576);
            if p.stage != "downloading" || p.downloaded == p.total || last_mb.swap(mb, Ordering::Relaxed) != mb {
                eprintln!("{}", serde_json::to_string(&p).unwrap());
            }
        }).await
    }.await;
    match result {
        Ok(path) => println!("{}", path.display()),
        Err(e) => { eprintln!("{e}"); std::process::exit(1); }
    }
}
