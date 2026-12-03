//! Local SFW filter for extension repos.
//!
//! Suwayomi only fetches repo indexes over HTTP, so Imu serves
//! `http://127.0.0.1:4568/sfw?url=<repo index.pb>`: it downloads the real index, drops every
//! extension the repo rates NSFW, and hands back the rest. The repo stays live (new extensions and
//! updates still arrive) without the NSFW part. Only the protobuf index format is supported.

use std::io::Read;

pub const PORT: u16 = 4568;

const NAME: u32 = 1; // store name
const EXTENSIONS: u32 = 101; // the extension list; each entry is field 1
const RATING: u32 = 7; // per extension: 1 safe, 2 mixed, 3 nsfw
const NSFW: u64 = 3;

pub fn serve() {
    let server = match tiny_http::Server::http(("127.0.0.1", PORT)) {
        Ok(s) => s,
        Err(e) => return eprintln!("sfw filter: cannot listen on {PORT}: {e}"),
    };
    for req in server.incoming_requests() {
        let res = match handle(req.url()) {
            Ok(body) => tiny_http::Response::from_data(body).with_header(
                "Content-Type: application/octet-stream".parse::<tiny_http::Header>().unwrap(),
            ),
            Err(e) => {
                eprintln!("sfw filter: {e}");
                tiny_http::Response::from_data(e.into_bytes()).with_status_code(502)
            }
        };
        let _ = req.respond(res);
    }
}

fn handle(path: &str) -> Result<Vec<u8>, String> {
    let upstream = path
        .strip_prefix("/sfw?url=")
        .map(percent_decode)
        .ok_or("expected /sfw?url=<index url>")?;
    // https only: this must not become a way to reach other local services.
    if !upstream.starts_with("https://") {
        return Err(format!("not an https url: {upstream}"));
    }
    let mut raw = Vec::new();
    ureq::get(&upstream)
        .call()
        .map_err(|e| format!("fetching {upstream}: {e}"))?
        .into_reader()
        .take(64 << 20)
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    if raw.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(&raw[..])
            .read_to_end(&mut out)
            .map_err(|e| format!("gunzip: {e}"))?;
        raw = out;
    }
    filter(&raw).ok_or_else(|| format!("{upstream} is not a protobuf repo index this filter understands"))
}

/// The index without NSFW-rated extensions, its name marked "(SFW)". None if it isn't a protobuf
/// index with an inline extension list.
pub fn filter(index: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(index.len());
    let mut saw_list = false;
    for f in fields(index)? {
        match (f.no, f.wire) {
            (NAME, 2) => {
                let name = format!("{} (SFW)", std::str::from_utf8(f.value).ok()?);
                put_bytes(&mut out, NAME, name.as_bytes());
            }
            (EXTENSIONS, 2) => {
                saw_list = true;
                let mut list = Vec::with_capacity(f.value.len());
                for e in fields(f.value)? {
                    let rating = fields(e.value)?.into_iter().find(|x| x.no == RATING && x.wire == 0);
                    if rating.map(|r| r.varint) != Some(NSFW) {
                        list.extend_from_slice(e.raw);
                    }
                }
                put_bytes(&mut out, EXTENSIONS, &list);
            }
            _ => out.extend_from_slice(f.raw),
        }
    }
    saw_list.then_some(out)
}

struct Field<'a> {
    no: u32,
    wire: u8,
    varint: u64,
    value: &'a [u8], // payload of a length-delimited field
    raw: &'a [u8],   // the whole field, key included
}

fn varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let mut n = 0u64;
    for shift in (0..64).step_by(7) {
        let c = *b.get(*i)?;
        *i += 1;
        n |= u64::from(c & 0x7f) << shift;
        if c < 0x80 {
            return Some(n);
        }
    }
    None
}

fn fields(b: &[u8]) -> Option<Vec<Field<'_>>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        let key = varint(b, &mut i)?;
        let (no, wire) = (u32::try_from(key >> 3).ok()?, (key & 7) as u8);
        let (mut v, mut value) = (0, &b[0..0]);
        match wire {
            0 => v = varint(b, &mut i)?,
            1 => i += 8,
            2 => {
                let len = usize::try_from(varint(b, &mut i)?).ok()?;
                value = b.get(i..i.checked_add(len)?)?;
                i += len;
            }
            5 => i += 4,
            _ => return None,
        }
        if no == 0 || i > b.len() {
            return None;
        }
        out.push(Field { no, wire, varint: v, value, raw: &b[start..i] });
    }
    Some(out)
}

fn put_varint(out: &mut Vec<u8>, mut n: u64) {
    loop {
        let b = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            return out.push(b);
        }
        out.push(b | 0x80);
    }
}

fn put_bytes(out: &mut Vec<u8>, no: u32, payload: &[u8]) {
    put_varint(out, u64::from(no) << 3 | 2);
    put_varint(out, payload.len() as u64);
    out.extend_from_slice(payload);
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (b[i], b.get(i + 1).copied().and_then(hex), b.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ext(name: &str, rating: u64) -> Vec<u8> {
        let mut e = Vec::new();
        put_bytes(&mut e, 1, name.as_bytes());
        put_varint(&mut e, u64::from(RATING) << 3);
        put_varint(&mut e, rating);
        e
    }

    #[test]
    fn drops_nsfw_keeps_safe_and_mixed_and_marks_name() {
        let mut list = Vec::new();
        for (n, r) in [("safe", 1), ("mixed", 2), ("nsfw", 3)] {
            put_bytes(&mut list, 1, &ext(n, r));
        }
        let mut index = Vec::new();
        put_bytes(&mut index, NAME, b"Repo");
        put_bytes(&mut index, 3, b"signing-key");
        put_bytes(&mut index, EXTENSIONS, &list);

        let out = filter(&index).unwrap();
        let top = fields(&out).unwrap();
        assert_eq!(top[0].value, b"Repo (SFW)");
        assert_eq!(top[1].raw, fields(&index).unwrap()[1].raw, "other fields untouched");
        let names: Vec<_> = fields(top[2].value)
            .unwrap()
            .iter()
            .map(|e| fields(e.value).unwrap()[0].value.to_vec())
            .collect();
        assert_eq!(names, vec![b"safe".to_vec(), b"mixed".to_vec()]);
    }

    #[test]
    fn rejects_non_protobuf() {
        assert!(filter(b"[{\"name\":\"json repo\"}]").is_none());
        assert_eq!(percent_decode("https%3A%2F%2Fa.b%2Fi.pb"), "https://a.b/i.pb");
    }
}
