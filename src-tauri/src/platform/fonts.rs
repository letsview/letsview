//! 설치된 글꼴 가족 이름(설정의 글꼴 고르기).
//!
//! fontconfig(`fc-list`)가 있으면 그것을 쓰고(리눅스, macOS 일부), 없으면 OS 글꼴 폴더의 TrueType·OpenType 파일에서
//! `name` 표(가족 이름)를 직접 읽는다(Windows, fontconfig 없는 macOS). 둘 다 안 되면 빈 목록 — 화면은 직접 입력도 받는다.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::tools::{self, Tool};

pub fn families() -> Vec<String> {
    if let Some(out) = tools::capture(Tool::FcList, [":", "family"]) {
        let v = parse_fc_list(&String::from_utf8_lossy(&out));
        if !v.is_empty() {
            return v;
        }
    }
    scan_font_dirs(&font_dirs())
}

/// fc-list 출력 한 줄 = "이름1,이름2(다른 언어 이름)" — 첫 이름만, 숨김(.로 시작) 빼고, 중복 없이 이름순
pub fn parse_fc_list(out: &str) -> Vec<String> {
    finish(out.lines().filter_map(|l| l.split(',').next()).map(|x| x.trim().to_string()).collect())
}

fn finish(mut v: Vec<String>) -> Vec<String> {
    v.retain(|x| !x.is_empty() && !x.starts_with('.'));
    v.sort_by_key(|x| x.to_lowercase());
    v.dedup();
    v
}

/// OS 별 글꼴 폴더(사용자 폴더 포함)
#[cfg(windows)]
fn font_dirs() -> Vec<PathBuf> {
    let mut v = vec![PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts")];
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        v.push(PathBuf::from(l).join("Microsoft\\Windows\\Fonts"));
    }
    v
}

#[cfg(target_os = "macos")]
fn font_dirs() -> Vec<PathBuf> {
    vec!["/System/Library/Fonts".into(), "/Library/Fonts".into(), super::paths::home_dir().join("Library/Fonts")]
}

#[cfg(not(any(windows, target_os = "macos")))]
fn font_dirs() -> Vec<PathBuf> {
    let home = super::paths::home_dir();
    vec!["/usr/share/fonts".into(), "/usr/local/share/fonts".into(), home.join(".local/share/fonts"), home.join(".fonts")]
}

fn scan_font_dirs(dirs: &[PathBuf]) -> Vec<String> {
    let mut v = Vec::new();
    for d in dirs {
        for e in walkdir::WalkDir::new(d).max_depth(4).into_iter().flatten() {
            let p = e.path();
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            if matches!(ext.as_str(), "ttf" | "otf" | "ttc" | "otc") {
                v.extend(read_family_names(p).unwrap_or_default());
            }
        }
    }
    finish(v)
}

/// 글꼴 파일(TTF·OTF, 모음 파일 TTC·OTC 포함)의 가족 이름들. 표 머리와 name 표만 읽는다(큰 CJK 글꼴도 빠르다).
pub fn read_family_names(path: &Path) -> std::io::Result<Vec<String>> {
    let mut f = File::open(path)?;
    let mut head = [0u8; 12];
    f.read_exact(&mut head)?;
    let offsets: Vec<u64> = if &head[0..4] == b"ttcf" {
        let n = u32::from_be_bytes([head[8], head[9], head[10], head[11]]).min(64) as usize;
        let mut buf = vec![0u8; n * 4];
        f.read_exact(&mut buf)?;
        buf.chunks(4).map(|c| u32::from_be_bytes([c[0], c[1], c[2], c[3]]) as u64).collect()
    } else {
        vec![0]
    };
    let mut out = Vec::new();
    for off in offsets {
        if let Some(name) = family_at(&mut f, off)? {
            out.push(name);
        }
    }
    Ok(out)
}

fn read_at(f: &mut File, off: u64, len: usize) -> std::io::Result<Vec<u8>> {
    let mut b = vec![0u8; len];
    f.seek(SeekFrom::Start(off))?;
    f.read_exact(&mut b)?;
    Ok(b)
}

fn be16(b: &[u8], i: usize) -> usize {
    u16::from_be_bytes([b[i], b[i + 1]]) as usize
}

fn be32(b: &[u8], i: usize) -> u64 {
    u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as u64
}

/// 한 글꼴(sfnt)의 가족 이름 — 이름 ID 16(대표 가족) 우선, 없으면 1. 영어(미국) Windows 이름을 먼저, 없으면 다른 Windows 이름, 그다음 Mac Roman.
fn family_at(f: &mut File, off: u64) -> std::io::Result<Option<String>> {
    let dir = read_at(f, off, 12)?;
    let n = be16(&dir, 4).min(256);
    let recs = read_at(f, off + 12, n * 16)?;
    let Some(name_off) = (0..n).find(|i| &recs[i * 16..i * 16 + 4] == b"name").map(|i| be32(&recs, i * 16 + 8)) else {
        return Ok(None);
    };
    let hdr = read_at(f, name_off, 6)?;
    let count = be16(&hdr, 2).min(2048);
    let str_base = name_off + be16(&hdr, 4) as u64;
    let rs = read_at(f, name_off + 6, count * 12)?;
    // (점수, 위치, 길이, Windows 인가) — 점수가 클수록 좋은 후보
    let mut best: Option<(u32, u64, usize, bool)> = None;
    for i in 0..count {
        let r = &rs[i * 12..i * 12 + 12];
        let (plat, enc, lang, id, len, so) = (be16(r, 0), be16(r, 2), be16(r, 4), be16(r, 6), be16(r, 8), be16(r, 10));
        if id != 1 && id != 16 {
            continue;
        }
        let win = plat == 3 && (enc == 1 || enc == 10);
        let mac = plat == 1 && enc == 0;
        if !win && !mac {
            continue;
        }
        let score = (if id == 16 { 100 } else { 0 }) + (if win { 10 } else { 0 }) + (if win && lang == 0x0409 { 5 } else { 0 });
        if best.is_none_or(|b| score > b.0) {
            best = Some((score, str_base + so as u64, len, win));
        }
    }
    let Some((_, at, len, win)) = best else { return Ok(None) };
    let raw = read_at(f, at, len.min(512))?;
    let name = if win {
        String::from_utf16_lossy(&raw.chunks(2).filter(|c| c.len() == 2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>())
    } else {
        raw.iter().map(|&c| c as char).collect()
    };
    let name = name.trim().to_string();
    Ok((!name.is_empty()).then_some(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fc_list_lines() {
        assert_eq!(parse_fc_list("B Font,B 글꼴\n.Hidden\nA Font\nb font\nA Font\n"), vec!["A Font", "B Font", "b font"]);
    }

    /// 글꼴 파일 직접 읽기 — 설치된 글꼴 중 fontconfig 가 아는 이름과 겹쳐야 한다(fc-list 가 있는 환경에서만 비교)
    #[test]
    fn name_table_reader_agrees_with_fontconfig() {
        let scanned = scan_font_dirs(&font_dirs());
        let Some(out) = tools::capture(Tool::FcList, [":", "family"]) else { return };
        if scanned.is_empty() {
            return; // 글꼴 폴더가 비어 있는 환경
        }
        let fc: Vec<String> = String::from_utf8_lossy(&out).lines().flat_map(|l| l.split(',').map(|x| x.trim().to_string())).collect();
        let hit = scanned.iter().filter(|s| fc.contains(s)).count();
        eprintln!("[fonts] 직접 읽은 가족 {} 개, fontconfig 와 일치 {} 개", scanned.len(), hit);
        assert!(hit * 10 >= scanned.len() * 9, "직접 읽은 {} 개 중 fontconfig 와 일치 {} 개", scanned.len(), hit);
    }
}
