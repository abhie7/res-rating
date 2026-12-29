//! A local copy of the site to try things on. Saves change the files in `data/` on this
//! computer and nothing else. It answers the same two requests GitHub does.

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

use domain::Dataset;
use journal::{Result, check, hash};
use serde_json::{Value, json};

use crate::{build::build, store};

const MAX_BODY: usize = 30_000_000;

pub fn serve(root: &Path, port: u16) -> Result<()> {
    build(root, &store::load(root)?, true)?;
    let listener =
        TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("Port {port}: {e}"))?;
    println!("Open http://localhost:{port}  (saves stay on this computer)");
    let saving = Mutex::new(());
    std::thread::scope(|scope| {
        for stream in listener.incoming().flatten() {
            let saving = &saving;
            scope.spawn(move || {
                if let Err(e) = answer(root, port, &stream, saving) {
                    eprintln!("{e}");
                }
            });
        }
    });
    Ok(())
}

fn answer(root: &Path, port: u16, stream: &TcpStream, saving: &Mutex<()>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.take(MAX_BODY as u64 + 65_536));
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let (method, target) = (
        parts.next().unwrap_or("").to_string(),
        parts.next().unwrap_or("").to_string(),
    );
    let (mut length, mut host, mut origin) = (0usize, String::new(), String::new());
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            let value = value.trim().to_string();
            match name.to_ascii_lowercase().as_str() {
                "content-length" => length = value.parse().unwrap_or(0),
                "host" => host = value,
                "origin" => origin = value,
                _ => {}
            }
        }
    }

    // Other websites open in the same browser must not be able to read or save here.
    let own = [format!("localhost:{port}"), format!("127.0.0.1:{port}")];
    if !own.contains(&host) {
        return reply(stream, "403 Forbidden", "text/plain", b"Unknown host");
    }
    match method.as_str() {
        "GET" => {
            let (status, file) = match find(&root.join("dist"), &target) {
                Some(file) => ("200 OK", file),
                None => ("404 Not Found", root.join("dist/404.html")),
            };
            let body = fs::read(&file)?;
            reply(stream, status, kind(&file), &body)
        }
        "POST" if target == "/graphql" && origin == format!("http://{host}") => {
            if length > MAX_BODY {
                return reply(stream, "413 Content Too Large", "text/plain", b"Too large");
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body)?;
            let _guard = saving.lock().unwrap_or_else(|e| e.into_inner());
            let answer = graphql(root, &body)
                .unwrap_or_else(|e| json!({ "errors": [{ "message": e }] }))
                .to_string();
            reply(stream, "200 OK", "application/json", answer.as_bytes())
        }
        _ => reply(
            stream,
            "405 Method Not Allowed",
            "text/plain",
            b"Not allowed",
        ),
    }
}

fn reply(mut stream: &TcpStream, status: &str, kind: &str, body: &[u8]) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)
}

/// Maps an address to a file inside `dist`, never outside it.
fn find(dist: &Path, target: &str) -> Option<PathBuf> {
    let path = target.split(['?', '#']).next()?.trim_start_matches('/');
    let mut bytes = Vec::new();
    let mut rest = path.bytes();
    while let Some(b) = rest.next() {
        bytes.push(if b == b'%' {
            let digits = [rest.next()?, rest.next()?];
            u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 16).ok()?
        } else {
            b
        });
    }
    let path = PathBuf::from(String::from_utf8(bytes).ok()?);
    if !path.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let mut file = dist.join(path);
    if file.is_dir() {
        file.push("index.html");
    }
    file.is_file().then_some(file)
}

fn kind(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "woff2" => "font/woff2",
        _ => "text/plain; charset=utf-8",
    }
}

fn graphql(root: &Path, body: &[u8]) -> Result<Value> {
    let request: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    let text = |name: &str| {
        fs::read_to_string(root.join("data").join(name)).map_err(|e| format!("{name}: {e}"))
    };
    let (restaurants, visits, categories) = (
        text("restaurants.json")?,
        text("visits.json")?,
        text("categories.json")?,
    );
    let head = hash([&*restaurants, &visits, &categories].concat().as_bytes());
    let input = &request["variables"]["input"];
    if input.is_null() {
        let blob = |text: String| json!({ "text": text, "isTruncated": false });
        return Ok(json!({ "data": { "repository": {
            "viewerPermission": "ADMIN",
            "ref": { "target": { "oid": head } },
            "restaurants": blob(restaurants),
            "visits": blob(visits),
            "categories": blob(categories),
        }}}));
    }

    if input["expectedHeadOid"] != head {
        return Ok(json!({ "errors": [{ "type": "STALE_DATA", "message": "Expected head oid" }] }));
    }
    let mut data = store::load(root)?;
    let mut photos = Vec::new();
    for file in input["fileChanges"]["additions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let bytes = base64(file["contents"].as_str().unwrap_or("")).ok_or("Bad file contents")?;
        match file["path"].as_str().unwrap_or("") {
            "data/restaurants.json" => {
                data.restaurants = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            }
            "data/visits.json" => {
                data.visits = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            }
            path => photos.push((path.to_string(), bytes)),
        }
    }
    check(&data)?;
    // A photo is only ever written or deleted under a name the checked data uses or used.
    let named = |d: &Dataset, path: &str| {
        d.restaurants
            .iter()
            .filter_map(|r| r.image.as_ref())
            .any(|i| path == format!("data/images/{i}"))
    };
    let old = store::load(root)?;
    for (path, bytes) in photos {
        if !named(&data, &path) {
            return Err(format!("Unexpected file {path}"));
        }
        let save = || {
            fs::create_dir_all(root.join("data/images"))?;
            fs::write(root.join(&path), &bytes)
        };
        save().map_err(|e: std::io::Error| format!("{path}: {e}"))?;
    }
    store::save(root, &data)?;
    for file in input["fileChanges"]["deletions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let path = file["path"].as_str().unwrap_or("");
        if named(&old, path) && !named(&data, path) {
            fs::remove_file(root.join(path)).map_err(|e| format!("{path}: {e}"))?;
        }
    }
    let message = input["message"]["headline"].as_str().unwrap_or("");
    println!("Saved here: {message}");
    build(root, &data, true)?;
    Ok(json!({ "data": { "createCommitOnBranch": { "commit": { "oid": "local" } } } }))
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0u32, 0);
    for b in text.trim_end_matches('=').bytes() {
        let value = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_and_stays_inside_dist() {
        assert_eq!(base64("w6kg4oK5").unwrap(), "é ₹".as_bytes());
        assert_eq!(base64("YQ==").unwrap(), b"a");
        assert_eq!(base64("a b"), None);
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(find(here, "/src/serve.rs?x=1").is_some());
        assert!(find(&here.join("src"), "/../Cargo.toml").is_none());
        assert!(find(&here.join("src"), "/%2e%2e/Cargo.toml").is_none());
        assert!(find(here, "//etc/passwd").is_none());
    }
}
