//! Lecture des fichiers .torrent (bencode) et des liens magnet.
//!
//! Tout ce qui arrive de l'extérieur (Explorateur, navigateur, presse-papiers) est
//! traité comme hostile : bornes de taille, de profondeur, et erreurs explicites.

use percent_encoding::percent_decode_str;
use sha1::{Digest, Sha1};

#[derive(Debug, Clone, PartialEq)]
pub struct TorrentInfo {
    pub name: String,
    pub size: u64,
    pub files: u32,
    pub infohash: String, // 40 caractères hexadécimaux, majuscules
}

#[derive(Debug, PartialEq)]
pub struct ParseError(pub String);

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn err<T>(msg: &str) -> Result<T, ParseError> {
    Err(ParseError(msg.to_string()))
}

const MAX_DEPTH: usize = 64;
const MAX_FILE_SIZE: u64 = 1 << 53;
pub const MAX_TORRENT_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug)]
enum B {
    Int(i64),
    Bytes(Vec<u8>),
    List(Vec<B>),
    Dict(Vec<(Vec<u8>, B)>),
}

impl B {
    fn get(&self, key: &[u8]) -> Option<&B> {
        match self {
            B::Dict(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

struct Parser<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn value(&mut self, depth: usize) -> Result<B, ParseError> {
        if depth > MAX_DEPTH {
            return err("imbrication démesurée");
        }
        match self.data.get(self.pos) {
            None => err("fin de données inattendue"),
            Some(b'i') => {
                let end = self.find(b'e')?;
                let text = std::str::from_utf8(&self.data[self.pos + 1..end]).map_err(|_| ParseError("entier illisible".into()))?;
                let n: i64 = text.parse().map_err(|_| ParseError("entier illisible".into()))?;
                self.pos = end + 1;
                Ok(B::Int(n))
            }
            Some(b'l') => {
                self.pos += 1;
                let mut out = Vec::new();
                while self.peek()? != b'e' {
                    out.push(self.value(depth + 1)?);
                }
                self.pos += 1;
                Ok(B::List(out))
            }
            Some(b'd') => {
                self.pos += 1;
                let mut out = Vec::new();
                while self.peek()? != b'e' {
                    let key = match self.value(depth + 1)? {
                        B::Bytes(k) => k,
                        _ => return err("clé de dictionnaire invalide"),
                    };
                    let v = self.value(depth + 1)?;
                    out.push((key, v));
                }
                self.pos += 1;
                Ok(B::Dict(out))
            }
            Some(c) if c.is_ascii_digit() => {
                let colon = self.find(b':')?;
                let len: usize = std::str::from_utf8(&self.data[self.pos..colon])
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| ParseError("chaîne mal formée".into()))?;
                let start = colon + 1;
                let end = start.checked_add(len).filter(|e| *e <= self.data.len()).ok_or_else(|| ParseError("chaîne tronquée".into()))?;
                self.pos = end;
                Ok(B::Bytes(self.data[start..end].to_vec()))
            }
            Some(c) => err(&format!("octet inattendu 0x{c:02x} à la position {}", self.pos)),
        }
    }

    fn peek(&self) -> Result<u8, ParseError> {
        self.data.get(self.pos).copied().ok_or_else(|| ParseError("fin de données inattendue".into()))
    }

    fn find(&self, byte: u8) -> Result<usize, ParseError> {
        self.data[self.pos..]
            .iter()
            .position(|b| *b == byte)
            .map(|i| self.pos + i)
            .ok_or_else(|| ParseError("donnée non terminée".into()))
    }
}

fn length(v: Option<&B>) -> Result<u64, ParseError> {
    match v {
        None => Ok(0),
        Some(B::Int(n)) if *n >= 0 && (*n as u64) <= MAX_FILE_SIZE => Ok(*n as u64),
        _ => err("taille de fichier invraisemblable"),
    }
}

/// Analyse un .torrent. L'empreinte est le SHA-1 des octets exacts de la section `info`.
pub fn parse_torrent(data: &[u8]) -> Result<TorrentInfo, ParseError> {
    if data.len() > MAX_TORRENT_BYTES {
        return err("fichier trop volumineux pour un .torrent");
    }
    if data.first() != Some(&b'd') {
        return err("ce fichier n'est pas un .torrent valide");
    }
    let mut p = Parser { data, pos: 1 };
    let mut info_span = None;
    let mut info = None;
    while p.peek()? != b'e' {
        let key = match p.value(1)? {
            B::Bytes(k) => k,
            _ => return err("clé de dictionnaire invalide"),
        };
        let start = p.pos;
        let v = p.value(1)?;
        if key == b"info" {
            info_span = Some((start, p.pos));
            info = Some(v);
        }
    }
    let (Some((a, b)), Some(info)) = (info_span, info) else {
        return err("section « info » absente du .torrent");
    };
    if !matches!(info, B::Dict(_)) {
        return err("section « info » invalide");
    }
    let infohash = hex_upper(&Sha1::digest(&data[a..b]));
    let name = match info.get(b"name.utf-8").or_else(|| info.get(b"name")) {
        Some(B::Bytes(n)) => String::from_utf8_lossy(n).into_owned(),
        _ => "(sans nom)".into(),
    };
    let (size, files) = match info.get(b"files") {
        Some(B::List(list)) => {
            let mut total: u64 = 0;
            for f in list {
                total = total.checked_add(length(f.get(b"length"))?).ok_or_else(|| ParseError("taille totale invraisemblable".into()))?;
            }
            (total, list.len() as u32)
        }
        _ => (length(info.get(b"length"))?, 1),
    };
    Ok(TorrentInfo { name, size, files, infohash })
}

pub fn hex_upper(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

const MAX_MAGNET: usize = 1024 * 1024;

/// Analyse un lien magnet : nom (dn) et empreinte (xt=urn:btih:, hex ou base32).
pub fn parse_magnet(link: &str) -> Result<TorrentInfo, ParseError> {
    let link = link.trim().trim_matches('"');
    if !link.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("magnet:")) {
        return err("ce lien n'est pas un magnet");
    }
    if link.len() > MAX_MAGNET {
        return err("lien magnet anormalement long");
    }
    if link.chars().any(|c| c.is_control()) {
        return err("lien magnet invalide (caractères de contrôle)");
    }
    let query = link[7..].trim_start_matches('?');
    let mut infohash = String::new();
    let mut name = String::new();
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let k = k.to_ascii_lowercase();
        let v = percent_decode_str(&v.replace('+', " ")).decode_utf8_lossy().into_owned();
        if (k == "xt" || k.starts_with("xt.")) && infohash.is_empty() {
            let lower = v.to_ascii_lowercase();
            if let Some(h) = lower.strip_prefix("urn:btih:").map(|_| &v[9..]) {
                if h.len() == 40 && h.bytes().all(|c| c.is_ascii_hexdigit()) {
                    infohash = h.to_ascii_uppercase();
                } else if h.len() == 32 && h.bytes().all(|c| c.is_ascii_alphabetic() || (b'2'..=b'7').contains(&c)) {
                    if let Ok(raw) = data_encoding::BASE32.decode(h.to_ascii_uppercase().as_bytes()) {
                        infohash = hex_upper(&raw);
                    }
                }
            }
        } else if k == "dn" && name.is_empty() {
            name = v.trim().to_string();
        }
    }
    if infohash.is_empty() {
        return err("lien magnet invalide (xt=urn:btih:... absent ou mal formé)");
    }
    if name.is_empty() {
        name = format!("Magnet {}", &infohash[..16]);
    }
    Ok(TorrentInfo { name, size: 0, files: 0, infohash })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn bencode_torrent(name: &str, size: u64, files: u32) -> Vec<u8> {
        let mut info = Vec::new();
        if files > 1 {
            info.extend(b"d5:filesl");
            for i in 0..files {
                let p = format!("f{i}.bin");
                info.extend(format!("d6:lengthi{}e4:pathl{}:{}ee", size / files as u64, p.len(), p).bytes());
            }
            info.extend(b"e");
        } else {
            info.extend(format!("d6:lengthi{size}e").bytes());
        }
        info.extend(format!("4:name{}:{}12:piece lengthi16384e6:pieces20:", name.len(), name).bytes());
        info.extend([0u8; 20]);
        info.push(b'e');
        let mut out = b"d8:announce14:http://t.test/4:info".to_vec();
        out.extend(&info);
        out.push(b'e');
        out
    }

    #[test]
    fn torrent_simple_et_multi() {
        let t = parse_torrent(&bencode_torrent("Mon Film", 1000, 1)).unwrap();
        assert_eq!((t.name.as_str(), t.size, t.files), ("Mon Film", 1000, 1));
        assert_eq!(t.infohash.len(), 40);
        let m = parse_torrent(&bencode_torrent("Serie", 3000, 3)).unwrap();
        assert_eq!((m.size, m.files), (3000, 3));
        assert_ne!(t.infohash, m.infohash);
    }

    #[test]
    fn torrent_hostile_refuse_sans_panique() {
        let good = bencode_torrent("X", 10, 1);
        for cut in 0..good.len() {
            assert!(parse_torrent(&good[..cut]).is_err());
        }
        for bad in [&b"<html>404</html>"[..], b"", b"d4:infoi1ee", b"d4:info9999999999999:xe",
                    b"d4:infod6:lengthi-5eee", b"d4:infod6:lengthi99999999999999999999999eee"] {
            assert!(parse_torrent(bad).is_err());
        }
        let deep = format!("d4:info{}{}e", "l".repeat(500), "e".repeat(500));
        assert!(parse_torrent(deep.as_bytes()).is_err());
    }

    #[test]
    fn magnets() {
        let hex = "C12FE1C06BBA254A9DC9F519B335AA7C1367A88A";
        let m = parse_magnet(&format!("magnet:?xt=urn:btih:{}&dn=S%C3%A9rie+C%2B%2B", hex.to_lowercase())).unwrap();
        assert_eq!((m.infohash.as_str(), m.name.as_str()), (hex, "Série C++"));
        let b32 = data_encoding::BASE32.encode(&(0..20).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap()).collect::<Vec<_>>());
        assert_eq!(parse_magnet(&format!("MAGNET:?XT=URN:BTIH:{b32}")).unwrap().infohash, hex);
        assert!(parse_magnet(&format!("magnet:?xt=urn:btih:{hex}")).unwrap().name.starts_with("Magnet "));
        for bad in ["http://x", "magnet:?dn=x", "magnet:?xt=urn:btih:court", &format!("magnet:?xt=urn:btih:{hex}\n& calc")] {
            assert!(parse_magnet(bad).is_err(), "{bad}");
        }
    }
}
