"""Extract the actual model-discovery Rust functions for isolated local checks.

Usage: python scripts/verify-model-discovery.py --output <temporary directory>
Run `cargo test` there. `cargo run --quiet` reads a Console test Key from stdin
and prints the resulting catalog. No Agent configuration is read or written.
"""

import argparse
import hashlib
import json
from pathlib import Path
import tomllib


def extract_tests(source: str) -> str:
    names = [
        "oceanway_catalog_discovers_new_models_across_all_summary_pages",
        "oceanway_catalog_rejects_incomplete_or_changed_summary_pages",
        "oceanway_catalog_keeps_authorized_models_when_public_metadata_fails",
        "oceanway_test_catalog_enriches_only_key_entitled_models_and_not_video_consent",
        "oceanway_id_only_gateways_recognize_exact_text_ids_but_never_override_media_metadata",
    ]
    tests = []
    for name in names:
        position = source.index(f"fn {name}(")
        start = source.rfind("    #[", 0, position)
        end = source.index("    #[", position)
        tests.append(source[start:end])
    return "\n".join(tests)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    repo = Path(__file__).resolve().parents[1]
    rust = repo / "apps/desktop/src-tauri"
    source = (rust / "src/oceanway.rs").read_text(encoding="utf-8")
    provider = (rust / "src/oceanway_images/provider.rs").read_text(encoding="utf-8")
    start = source.index("#[derive(Clone, Serialize, Deserialize)]\npub struct Model")
    end = source.rfind("#[derive(Serialize)]", start, source.index("pub struct DetectedApp"))
    models = source[start:end]
    network = source[source.index("const MODEL_SUMMARIES_PATH:"):source.index("fn selected_codex_chat_models(")]
    parsing = source[source.index("fn catalog_model("):source.index("pub fn oceanway_mcp_details(")]
    parsing = parsing.rstrip().removesuffix("#[tauri::command]")
    image = provider[provider.index("pub(crate) fn image_model_id("):provider.index("fn valid_model(")]
    content = (
        'use serde::{Serialize,Deserialize};\nuse serde_json::{Value,json};\n'
        'use std::{collections::HashSet,time::Duration};\n'
        'const ORIGIN: &str = "https://console.oceanway.tech";\n'
        'const API_BASE: &str = "https://console.oceanway.tech/v1";\n'
        + models + network + parsing
        + "\nmod oceanway_images {\n" + image + "\n}\n"
        + "#[cfg(test)] mod tests { use super::*;\n" + extract_tests(source) + "}\n"
        + '''#[tokio::main]
async fn main() {
    use std::io::Read;
    let mut key = String::new();
    std::io::stdin().read_to_string(&mut key).unwrap();
    assert!(!key.trim().is_empty(), "Provide a Console test Key on stdin");
    let result = fetch_models(key.trim(), API_BASE).await.unwrap();
    println!("{}", serde_json::to_string(&result).unwrap());
}
'''
    )
    packages = tomllib.loads((rust / "Cargo.lock").read_text(encoding="utf-8"))["package"]
    def version(name: str, prefix: str = "") -> str:
        return next(p["version"] for p in packages if p["name"] == name and p["version"].startswith(prefix))
    manifest = f'''[package]
name = "oceanway-catalog-verification"
version = "0.1.0"
edition = "2021"
[dependencies]
serde = {{ version = "={version('serde')}", features = ["derive"] }}
serde_json = "={version('serde_json')}"
reqwest = {{ version = "={version('reqwest', '0.12.')}", default-features = false, features = ["rustls-tls", "json", "stream"] }}
tokio = {{ version = "={version('tokio')}", features = ["macros", "rt-multi-thread", "time", "net"] }}
chrono = "={version('chrono')}"
axum = "={version('axum')}"
'''
    output = args.output.resolve()
    (output / "src/resources").mkdir(parents=True, exist_ok=True)
    (output / "src/main.rs").write_text(content, encoding="utf-8")
    (output / "Cargo.toml").write_text(manifest, encoding="utf-8")
    (output / "src/resources/known_text_models.txt").write_bytes((rust / "src/resources/known_text_models.txt").read_bytes())
    evidence = {"source": "apps/desktop/src-tauri/src/oceanway.rs", "sha256": hashlib.sha256(source.encode()).hexdigest()}
    (output / "source.json").write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({**evidence, "output": str(output)}))


if __name__ == "__main__":
    main()
