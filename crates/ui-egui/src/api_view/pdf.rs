//! An answer that is a PDF (a report server's, say): told by its `Content-Type`, or by how it starts
//! (`%PDF-`, for a server that sends it as `application/octet-stream` or as a download). The tab
//! shows its size rather than its bytes as text, and opens it with the system's PDF program (a
//! copy in [`folder`]) or saves it where it is asked to.

use std::path::{Path, PathBuf};

use super::body::{Part, PartValue, Payload};

/// The folder (in the system's temporary folder) the answers' PDFs are copied to, to be opened by
/// the system's program: what the desktop's [`crate::Services::open_file`] opens, and nothing else.
pub fn folder() -> PathBuf {
    std::env::temp_dir().join("monun-pdf")
}

/// How long a copy in [`folder`] is kept: older ones go as a new one is written.
const KEPT_SECS: u64 = 24 * 60 * 60;

/// Whether an answer with `headers` and `body` is a PDF.
pub fn is_pdf(headers: &[(String, String)], body: &[u8]) -> bool {
    let said = header(headers, "content-type").is_some_and(|v| v.to_ascii_lowercase().contains("application/pdf"));
    !body.is_empty() && (said || body.starts_with(b"%PDF-"))
}

/// The value of the header `name` (regardless of case).
fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}

/// The name an answer's PDF is kept by: the one its `Content-Disposition` gives, else the request's
/// own (`hint`, [`name_hint`]), else `sent` (when the request went); a name a file can take, ending
/// in `.pdf`.
pub fn file_name(headers: &[(String, String)], hint: Option<&str>, sent: &str) -> String {
    let given = header(headers, "content-disposition").and_then(disposition_name);
    let name = [given.as_deref(), hint, Some(sent)].into_iter().flatten().map(safe_name).find(|n| !n.is_empty()).unwrap_or_else(|| "answer".into());
    if name.to_ascii_lowercase().ends_with(".pdf") { name } else { format!("{name}.pdf") }
}

/// The file name a `Content-Disposition` gives: `filename*=UTF-8''…` (percent-encoded) first, then
/// `filename="…"` (or unquoted).
fn disposition_name(v: &str) -> Option<String> {
    let params: Vec<(String, &str)> =
        v.split(';').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim())).collect();
    let extended = params.iter().find(|(k, _)| k == "filename*").and_then(|(_, v)| {
        let (charset, rest) = v.split_once('\'')?;
        let (_, encoded) = rest.split_once('\'')?;
        let bytes = percent_decode(encoded, false);
        match charset.to_ascii_lowercase().as_str() {
            "utf-8" | "" => String::from_utf8(bytes).ok(),
            _ => Some(monun_engine::docs::decode_text_file(&bytes).0),
        }
    });
    extended.or_else(|| {
        let (_, v) = params.iter().find(|(k, _)| k == "filename")?;
        let v = v.trim_matches('"');
        // A server that percent-encodes the plain one (as many Korean ones do).
        let decoded = if v.contains('%') { String::from_utf8(percent_decode(v, false)).ok() } else { None };
        Some(decoded.unwrap_or_else(|| v.to_string()))
    })
}

/// The name the request gives the file it asks for: the value of its body's field whose name ends
/// in `filename` (`exportFileName`, `fileName`), in a form (`a=1&b=2`), a JSON object or form data.
pub fn name_hint(payload: &Payload) -> Option<String> {
    let named = |k: &str| k.to_ascii_lowercase().ends_with("filename");
    match payload {
        Payload::Text(t) => {
            let t = t.trim();
            if t.starts_with('{') {
                let j: serde_json::Value = serde_json::from_str(t).ok()?;
                j.as_object()?.iter().find(|(k, _)| named(k)).and_then(|(_, v)| v.as_str()).map(str::to_string)
            } else {
                t.split('&').filter_map(|p| p.split_once('=')).find_map(|(k, v)| {
                    let k = String::from_utf8(percent_decode(k.trim(), true)).ok()?;
                    if named(&k) { String::from_utf8(percent_decode(v.trim(), true)).ok() } else { None }
                })
            }
        }
        Payload::Form { parts, .. } => parts.iter().find_map(|Part { name, value, .. }| match value {
            PartValue::Text(v) if named(name) => Some(v.clone()),
            _ => None,
        }),
        Payload::Empty | Payload::File(_) => None,
    }
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty())
}

/// `s` with `%XX` turned back into its bytes (and, in a form, `+` into a space).
fn percent_decode(s: &str, form: bool) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        let hex = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (c, hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (b'+', _) if form => {
                out.push(b' ');
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// `name` as a file can be called on Windows: its folders dropped, the characters Windows refuses
/// made `_`, no dot or space at its end.
fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let clean: String = base.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    clean.trim().trim_end_matches(['.', ' ']).to_string()
}

/// Now as a file name: `YYYYMMDD-HHMMSS`, local time.
pub fn stamp() -> String {
    use monun_engine::core::date;
    let Some(ms) = date::unix_now_ms() else { return "answer".into() };
    let local = ms + date::local_offset_ms();
    let day = (local / 86_400_000.0).floor();
    let (y, m, d) = date::civil_from_days(day as i64);
    let secs = ((local - day * 86_400_000.0) / 1000.0).floor() as i64;
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

/// Writes `bytes` as `name` in [`folder`], to be opened: beside an older copy still open (a PDF
/// program holds it) as `name (2).pdf` and so on. Copies older than a day go. Its path.
pub fn temp_copy(name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = folder();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    forget_old(&dir);
    let stem = name.strip_suffix(".pdf").or_else(|| name.strip_suffix(".PDF")).unwrap_or(name);
    let mut last = String::new();
    for n in 1..=20 {
        let path = if n == 1 { dir.join(name) } else { dir.join(format!("{stem} ({n}).pdf")) };
        match std::fs::write(&path, bytes) {
            Ok(()) => return Ok(path),
            Err(e) => last = format!("{}: {e}", path.display()),
        }
    }
    Err(last)
}

/// Deletes the copies in `dir` older than [`KEPT_SECS`].
fn forget_old(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let old = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() > KEPT_SECS);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn a_pdf_is_told_by_its_type_or_by_how_it_starts() {
        assert!(is_pdf(&h(&[("Content-Type", "application/pdf")]), b"anything"));
        assert!(is_pdf(&h(&[("Content-Type", "application/octet-stream")]), b"%PDF-1.7\n..."));
        assert!(is_pdf(&[], b"%PDF-1.4"));
        assert!(!is_pdf(&h(&[("Content-Type", "application/json")]), b"{\"ok\":true}"));
        assert!(!is_pdf(&h(&[("Content-Type", "application/pdf")]), b""), "nothing to open");
    }

    #[test]
    fn its_name_comes_from_the_answer_then_the_request_then_the_time() {
        let sent = "20260102-030405";
        let cd = |v: &str| h(&[("Content-Disposition", v)]);
        assert_eq!(file_name(&cd("attachment; filename=\"monthly report.pdf\""), Some("other"), sent), "monthly report.pdf");
        assert_eq!(file_name(&cd("attachment; filename*=UTF-8''%EC%A6%9D%EB%AA%85%EC%84%9C.pdf; filename=\"x.pdf\""), None, sent), "증명서.pdf");
        assert_eq!(file_name(&cd("attachment; filename=%EC%A6%9D%EB%AA%85%EC%84%9C.pdf"), None, sent), "증명서.pdf");
        assert_eq!(file_name(&[], Some("receipt_A01"), sent), "receipt_A01.pdf");
        assert_eq!(file_name(&[], Some("../a:b?.PDF"), sent), "a_b_.PDF");
        assert_eq!(file_name(&[], None, sent), "20260102-030405.pdf");
    }

    #[test]
    fn the_request_names_the_file_by_a_field_ending_in_filename() {
        let form = Payload::Text("reportName=a.rpt&exportFileName=%EC%84%A4%EB%AA%85+one&data=%7B%7D".into());
        assert_eq!(name_hint(&form).as_deref(), Some("설명 one"));
        assert_eq!(name_hint(&Payload::Text(r#"{"fileName": "b-1", "n": 2}"#.into())).as_deref(), Some("b-1"));
        let parts = vec![Part { name: "FileName".into(), value: PartValue::Text("c".into()), content_type: String::new() }];
        assert_eq!(name_hint(&Payload::Form { boundary: "x".into(), parts }).as_deref(), Some("c"));
        assert_eq!(name_hint(&Payload::Text("a=1&b=2".into())), None);
        assert_eq!(name_hint(&Payload::Empty), None);
    }

    #[test]
    fn a_copy_takes_another_name_beside_one_it_cant_write() {
        let name = format!("monun-test-{}.pdf", std::process::id());
        let first = temp_copy(&name, b"%PDF-1").unwrap();
        assert_eq!(first, folder().join(&name));
        assert_eq!(std::fs::read(&first).unwrap(), b"%PDF-1");
        // A folder in the way stands for a file a PDF program holds open.
        let blocked = folder().join(format!("monun-test-{}-busy.pdf", std::process::id()));
        std::fs::create_dir_all(&blocked).unwrap();
        let second = temp_copy(&blocked.file_name().unwrap().to_string_lossy(), b"%PDF-2").unwrap();
        assert_eq!(second, folder().join(format!("monun-test-{}-busy (2).pdf", std::process::id())));
        let _ = std::fs::remove_file(first);
        let _ = std::fs::remove_file(second);
        let _ = std::fs::remove_dir(blocked);
    }
}
