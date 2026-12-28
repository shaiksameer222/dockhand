use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=DOCKHAND_WEB_BUILD");
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let web_dir = Path::new(&manifest_dir).join("../../web");
    let dist_index = web_dir.join("dist/index.html");
    let mode = std::env::var("DOCKHAND_WEB_BUILD").unwrap_or_else(|_| "auto".into());

    println!("cargo:rerun-if-changed={}", web_dir.join("src").display());
    println!(
        "cargo:rerun-if-changed={}",
        web_dir.join("index.html").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        web_dir.join("package.json").display()
    );

    match mode.as_str() {
        "skip" => {
            if !dist_index.exists() {
                println!(
                    "cargo:warning=DOCKHAND_WEB_BUILD=skip and web/dist/index.html is missing; UI routes will return a setup notice."
                );
            }
        }
        "always" => {
            run_npm_build(&web_dir);
        }
        _ => {
            if dist_index.exists() {
                return;
            }
            if web_dir.join("package.json").exists() && npm_available() {
                run_npm_build(&web_dir);
            } else {
                println!(
                    "cargo:warning=web/dist/index.html not found and npm is unavailable; build the frontend with `make build-web` or set DOCKHAND_WEB_BUILD=skip."
                );
            }
        }
    }
}

fn npm_available() -> bool {
    Command::new("npm")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn run_npm_build(web_dir: &Path) {
    let status = Command::new("npm")
        .args(["run", "build"])
        .current_dir(web_dir)
        .status()
        .expect("failed to execute npm run build");
    if !status.success() {
        panic!("frontend build failed (`npm run build` in web/)");
    }
}
