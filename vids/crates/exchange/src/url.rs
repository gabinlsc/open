//! Chemins de fichiers en adresses `file://`, et retour.

/// `C:\Mes films\été.mp4` devient `file:///C:/Mes%20films/%C3%A9t%C3%A9.mp4`.
pub fn to_url(path: &str) -> String {
    let slashed = path.replace('\\', "/");
    let (host, rest) = match slashed.strip_prefix("//") {
        // Dossier partagé : \\serveur\partage.
        Some(r) => ("file://", r.to_owned()),
        None => ("file:///", slashed.trim_start_matches('/').to_owned()),
    };
    let mut out = host.to_owned();
    for b in rest.bytes() {
        if b.is_ascii_alphanumeric() || b"/:-_.~()!'".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        let hex = b.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        match hex {
            Some(v) if c == b'%' => {
                out.push(v);
                i += 3;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Accepte ce qu'écrivent les autres : `file://localhost/C%3a/…`, `file:///…`, ou un chemin tel quel.
pub fn from_url(url: &str) -> String {
    let url = url.trim();
    let Some(rest) = url.strip_prefix("file:") else { return url.to_owned() };
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let path = decode(rest);
    let bare = path.trim_start_matches('/');
    let drive = bare.as_bytes().get(1) == Some(&b':') && bare.as_bytes().first().is_some_and(u8::is_ascii_alphabetic);
    if drive {
        return bare.replace('/', "\\");
    }
    if path.starts_with('/') { path } else { format!("\\\\{}", path.replace('/', "\\")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_unix_and_shared_paths_come_back_whole() {
        for p in ["C:\\Mes films\\été 100%.mp4", "/home/moi/a b#c.mov", "\\\\serveur\\rushes\\a.mov"] {
            assert_eq!(from_url(&to_url(p)), p);
        }
        assert_eq!(from_url("file://localhost/C%3a/Films/a%20b.mov"), "C:\\Films\\a b.mov");
        assert_eq!(from_url("D:/x.mov"), "D:/x.mov");
    }
}
