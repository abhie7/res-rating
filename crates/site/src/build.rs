//! Writes the finished website to `dist/`.

use std::{fs, path::Path, process::Command};

use domain::{Dataset, Restaurant};
use journal::{Ctx, Result, hash, pages};

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn read_text(path: &Path) -> Result<String> {
    String::from_utf8(read(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

/// Runs a tool and returns what it printed.
fn output(name: &str, command: &mut Command) -> Result<String> {
    let out = command.output().map_err(|e| format!("{name}: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}

fn tailwind(root: &Path) -> Result<String> {
    let bin = root
        .join(".tools/tailwindcss")
        .canonicalize()
        .map_err(|_| "Tailwind is missing. Run scripts/tailwind.sh first.")?;
    output(
        "Tailwind",
        Command::new(bin)
            .args(["--input", "static/app.css", "--minify"])
            .current_dir(root),
    )
}

/// Compiles the parts the edit page needs to WebAssembly.
fn wasm(root: &Path) -> Result<Vec<u8>> {
    let target = "wasm32-unknown-unknown";
    output(
        "cargo",
        Command::new("cargo")
            .args(["build", "--locked", "--release", "--lib", "-p", "site"])
            .args(["--target", target, "--target-dir", "target"])
            .current_dir(root),
    )?;
    read(&root.join(format!("target/{target}/release/journal.wasm")))
}

struct Output<'a> {
    dir: &'a Path,
    base: &'a str,
    /// Addresses to save for offline reading, and a digest of what is in them.
    urls: Vec<String>,
    digest: String,
}

impl Output<'_> {
    fn write(&self, path: &str, bytes: &[u8]) -> Result<()> {
        let file = self.dir.join(path);
        let fail = |e| format!("{}: {e}", file.display());
        fs::create_dir_all(file.parent().unwrap_or(self.dir)).map_err(fail)?;
        fs::write(&file, bytes).map_err(fail)
    }

    fn offline(&mut self, path: &str, bytes: &[u8]) -> Result<String> {
        self.write(path, bytes)?;
        self.digest += &hash(bytes);
        let url = format!("{}/{}", self.base, path.trim_end_matches("index.html"));
        self.urls.push(url.clone());
        Ok(url)
    }

    /// Writes `assets/name.HASH.ext`, so browsers can keep it for good.
    fn asset(&mut self, name: &str, ext: &str, bytes: &[u8]) -> Result<String> {
        self.offline(&format!("assets/{name}.{}.{ext}", hash(bytes)), bytes)
    }
}

/// `local` sends saves to this computer instead of GitHub.
pub fn build(root: &Path, data: &Dataset, local: bool) -> Result<()> {
    let env = |name: &str, default: &str| {
        std::env::var(name)
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| default.into())
    };
    let base = if local {
        String::new()
    } else {
        env("BASE_PATH", "/res-rating").trim_end_matches('/').into()
    };

    // Everything that can fail comes before the old site is removed.
    let css = tailwind(root)?;
    let wasm = wasm(root)?;
    let dist = root.join("dist");
    if dist.exists() {
        fs::remove_dir_all(&dist).map_err(|e| format!("dist: {e}"))?;
    }
    let stat = root.join("static");
    let mut out = Output {
        dir: &dist,
        base: &base,
        urls: vec![],
        digest: String::new(),
    };
    let mut fixed = |file: &str, ext: &str| -> Result<String> {
        let name = file.rsplit('/').next().unwrap_or(file);
        out.asset(name, ext, &read(&stat.join(format!("{file}.{ext}")))?)
    };
    let font = fixed("host-grotesk", "woff2")?;
    let mono = fixed("geist-mono", "woff2")?;
    let (app_js, directory_js, edit_js, photos_js) = (
        fixed("js/app", "js")?,
        fixed("js/directory", "js")?,
        fixed("js/edit", "js")?,
        fixed("js/photos", "js")?,
    );
    let css = css
        .replace("host-grotesk.woff2", &font)
        .replace("geist-mono.woff2", &mono);

    // Only the owner saving needs this, so it is not part of the offline copy.
    let wasm_path = format!("assets/journal.{}.wasm", hash(&wasm));
    out.write(&wasm_path, &wasm)?;
    let ctx = Ctx {
        css: out.asset("app", "css", css.as_bytes())?,
        wasm: format!("{base}/{wasm_path}"),
        base: base.clone(),
        repo: env("GITHUB_REPOSITORY", "abhie7/res-rating"),
        api: if local {
            "/graphql".into()
        } else {
            "https://api.github.com/graphql".into()
        },
        font,
        app_js,
        directory_js,
        edit_js,
        photos_js,
        ..Ctx::default()
    };

    for (path, body) in pages(data, ctx)?.files {
        if path == "version.json" {
            out.write(&path, body.as_bytes())?;
        } else {
            out.offline(&path, body.as_bytes())?;
        }
    }
    // Photos are kept for offline use when first seen, not up front.
    for name in data.restaurants.iter().flat_map(Restaurant::files) {
        let bytes = read(&root.join("data/images").join(name))?;
        out.write(&format!("assets/{name}"), &bytes)?;
    }
    for icon in [
        "icon.svg",
        "icon-192.png",
        "icon-512.png",
        "apple-touch-icon.png",
    ] {
        let bytes = read(&stat.join("icons").join(icon))?;
        out.offline(&format!("icons/{icon}"), &bytes)?;
    }
    let manifest = read_text(&stat.join("manifest.json"))?.replace("__BASE__", &base);
    out.offline("manifest.json", manifest.as_bytes())?;
    out.write("fonts-OFL.txt", &read(&stat.join("fonts-OFL.txt"))?)?;

    // Last, because it lists everything above.
    let worker = read_text(&stat.join("sw.js"))?;
    let version = hash((out.digest.clone() + &worker).as_bytes());
    let urls = serde_json::to_string(&out.urls).map_err(|e| e.to_string())?;
    let worker = worker
        .replace("__VERSION__", &version)
        .replace("__BASE__", &base)
        .replace("[\"__FILES__\"]", &urls);
    out.write("sw.js", worker.as_bytes())?;
    println!("Built the site for {base}/");
    Ok(())
}
