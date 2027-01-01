//! Sert la vraie application à un navigateur : `cargo run -p openvids-app --example banc --no-default-features
//! --features bench -- <dossier ui/dist> <port>`. Pour les essais et les captures ; rien de ceci n'est livré.
//!
//! Le serveur n'écoute que sur cette machine et ne sait faire que ça : pages de l'interface, commandes, souris, image.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use openvids_app::dto::Which;
use openvids_app::gestures::Pointer;
use openvids_app::shell::bench::{Bench, Reply};

const SHIM: &str = include_str!("banc.js");

fn answer(s: &mut TcpStream, code: u16, kind: &str, body: &[u8]) -> std::io::Result<()> {
    write!(
        s,
        "HTTP/1.1 {code} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\r\n",
        body.len()
    )?;
    s.write_all(body)
}

fn page(dir: &Path, path: &str) -> Option<(String, Vec<u8>)> {
    let path = path.split('?').next()?.trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    if path.contains("..") {
        return None;
    }
    let mut data = std::fs::read(dir.join(path)).ok()?;
    let kind = match path.rsplit('.').next()? {
        "html" => {
            let html = String::from_utf8(data).ok()?.replace("<head>", &format!("<head><script>{SHIM}</script>"));
            data = html.into_bytes();
            "text/html; charset=utf-8"
        }
        "js" => "text/javascript",
        "css" => "text/css",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "json" => "application/json",
        _ => "application/octet-stream",
    };
    Some((kind.to_owned(), data))
}

fn mouse(bench: &Bench, v: &serde_json::Value) -> String {
    let mut cursor = "default";
    for e in v.as_array().into_iter().flatten() {
        let n = |k: &str| e[k].as_f64().unwrap_or(0.0);
        let on = |k: &str| e[k].as_bool().unwrap_or(false);
        let p = Pointer { x: n("x"), y: n("y"), shift: on("shift"), alt: on("alt"), ctrl: on("ctrl") };
        let which = if e["monitor"] == "source" { Which::Source } else { Which::Program };
        cursor = bench.mouse(which, e["kind"].as_str().unwrap_or(""), &p, n("notches"));
    }
    cursor.to_owned()
}

fn serve(bench: &Bench, dir: &Path, mut s: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(s.try_clone()?);
    s.set_nodelay(true)?;
    loop {
        let mut first = String::new();
        if reader.read_line(&mut first)? == 0 {
            return Ok(());
        }
        let mut len = 0usize;
        loop {
            let mut h = String::new();
            reader.read_line(&mut h)?;
            if h.trim().is_empty() {
                break;
            }
            if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                len = v.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0; len];
        reader.read_exact(&mut body)?;
        let json = || serde_json::from_slice::<serde_json::Value>(&body).unwrap_or(serde_json::json!({}));
        let path = first.split(' ').nth(1).unwrap_or("/").to_owned();
        if let Some(cmd) = path.strip_prefix("/@cmd/") {
            match bench.invoke(cmd, json()) {
                Ok(Reply::Json(j)) => answer(&mut s, 200, "application/json", j.as_bytes())?,
                Ok(Reply::Bytes(b)) => answer(&mut s, 200, "application/octet-stream", &b)?,
                Err(e) => answer(&mut s, 400, "application/json", e.to_string().as_bytes())?,
            }
        } else if path == "/@mouse" {
            answer(&mut s, 200, "text/plain", mouse(bench, &json()).as_bytes())?;
        } else if path == "/@carte" {
            bench.lose_card();
            answer(&mut s, 200, "text/plain", b"")?;
        } else if path == "/@poll" {
            let events = bench.poll();
            let events: Vec<String> = events.iter().map(|(n, p)| format!("[{n:?},{p}]")).collect();
            let (drawn, complete) = bench.drawn();
            let body = format!("{{\"drawn\":{drawn},\"complete\":{complete},\"events\":[{}]}}", events.join(","));
            answer(&mut s, 200, "application/json", body.as_bytes())?;
        } else if let Some((kind, data)) = page(dir, &path) {
            answer(&mut s, 200, &kind, &data)?;
        } else {
            answer(&mut s, 404, "text/plain", b"absent")?;
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let dir = PathBuf::from(args.get(1).map_or("ui/dist", |s| s.as_str()));
    let port: u16 = args.get(2).and_then(|p| p.parse().ok()).unwrap_or(5180);
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    Bench::run(move |bench| {
        let bench = Arc::new(bench);
        println!("banc prêt : http://127.0.0.1:{port}/");
        for s in listener.incoming().flatten() {
            let (bench, dir) = (bench.clone(), dir.clone());
            std::thread::spawn(move || serve(&bench, &dir, s));
        }
    })?;
    Ok(())
}
