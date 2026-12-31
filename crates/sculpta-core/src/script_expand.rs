//! Variabel + loop format skrip .sculpt (preprocessor):
//! ```text
//! let jarak = 2.5
//! for i in 0..4
//!   box rumah_$i 1 1 1 at ${i * jarak} 0 0.5
//! endfor
//! repeat 3 as j
//!   sphere bola_$j 0.3 at $j 2 0.3
//! endrepeat
//! ```
//! `for i in a..b` eksklusif ujung atas (seperti Rust),
//! `a..=b` inklusif, `[step s]` opsional. `repeat n [as i]`
//! mengulang n kali (i mulai 0). Substitusi `$nama` dan
//! `${ekspresi}` (aritmetika + - * / % kurung, variabel).
//! Blok boleh bersarang. Baris hasil mempertahankan nomor
//! baris asal untuk pesan error.
use std::collections::HashMap;

type Vars = HashMap<String, f64>;

fn fmt_num(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{:.6}", v).trim_end_matches('0')
            .trim_end_matches('.').to_string()
    }
}

/// Evaluasi ekspresi aritmetika sederhana dengan variabel.
fn eval_expr(src: &str, vars: &Vars, line: usize)
    -> Result<f64, String> {
    let chars: Vec<char> = src.chars().collect();
    let mut pos = 0usize;
    fn peek(chars: &[char], pos: usize) -> Option<char> {
        chars.get(pos).copied()
    }
    fn skip_ws(chars: &[char], pos: &mut usize) {
        while peek(chars, *pos).map(|c| c.is_whitespace())
            .unwrap_or(false) { *pos += 1; }
    }
    fn parse_expr(chars: &[char], pos: &mut usize, vars: &Vars,
                  line: usize) -> Result<f64, String> {
        let mut v = parse_term(chars, pos, vars, line)?;
        loop {
            skip_ws(chars, pos);
            match peek(chars, *pos) {
                Some('+') => { *pos += 1;
                    v += parse_term(chars, pos, vars, line)?; }
                Some('-') => { *pos += 1;
                    v -= parse_term(chars, pos, vars, line)?; }
                _ => break,
            }
        }
        Ok(v)
    }
    fn parse_term(chars: &[char], pos: &mut usize, vars: &Vars,
                  line: usize) -> Result<f64, String> {
        let mut v = parse_factor(chars, pos, vars, line)?;
        loop {
            skip_ws(chars, pos);
            match peek(chars, *pos) {
                Some('*') => { *pos += 1;
                    v *= parse_factor(chars, pos, vars, line)?; }
                Some('/') => { *pos += 1;
                    let d = parse_factor(chars, pos, vars, line)?;
                    if d == 0.0 {
                        return Err(format!(
                            "baris {}: pembagian nol di ekspresi",
                            line));
                    }
                    v /= d; }
                Some('%') => { *pos += 1;
                    let d = parse_factor(chars, pos, vars, line)?;
                    if d == 0.0 {
                        return Err(format!(
                            "baris {}: modulo nol di ekspresi", line));
                    }
                    v %= d; }
                _ => break,
            }
        }
        Ok(v)
    }
    fn parse_factor(chars: &[char], pos: &mut usize, vars: &Vars,
                    line: usize) -> Result<f64, String> {
        skip_ws(chars, pos);
        match peek(chars, *pos) {
            Some('-') => { *pos += 1;
                Ok(-parse_factor(chars, pos, vars, line)?) }
            Some('+') => { *pos += 1;
                parse_factor(chars, pos, vars, line) }
            Some('(') => {
                *pos += 1;
                let v = parse_expr(chars, pos, vars, line)?;
                skip_ws(chars, pos);
                if peek(chars, *pos) != Some(')') {
                    return Err(format!(
                        "baris {}: kurung tutup hilang di ekspresi",
                        line));
                }
                *pos += 1;
                Ok(v)
            }
            Some(c) if c.is_ascii_digit() || c == '.' => {
                let start = *pos;
                while peek(chars, *pos)
                    .map(|c| c.is_ascii_digit() || c == '.')
                    .unwrap_or(false) { *pos += 1; }
                let s: String = chars[start..*pos].iter().collect();
                s.parse::<f64>().map_err(|_| format!(
                    "baris {}: angka '{}' tidak valid", line, s))
            }
            Some(c) if c.is_alphabetic() || c == '_' => {
                let start = *pos;
                while peek(chars, *pos)
                    .map(|c| c.is_alphanumeric() || c == '_')
                    .unwrap_or(false) { *pos += 1; }
                let name: String =
                    chars[start..*pos].iter().collect();
                vars.get(&name).copied().ok_or_else(|| format!(
                    "baris {}: variabel '{}' tidak dikenal",
                    line, name))
            }
            other => Err(format!(
                "baris {}: ekspresi tidak valid di dekat {:?}",
                line, other)),
        }
    }
    let v = parse_expr(&chars, &mut pos, vars, line)?;
    skip_ws(&chars, &mut pos);
    if pos != chars.len() {
        return Err(format!(
            "baris {}: sisa ekspresi tidak dikenal: '{}'",
            line, src[pos..].trim()));
    }
    if !v.is_finite() {
        return Err(format!(
            "baris {}: hasil ekspresi tidak berhingga", line));
    }
    Ok(v)
}

/// Substitusi $nama dan ${ekspresi} dalam satu baris.
fn substitute(text: &str, vars: &Vars, line: usize)
    -> Result<String, String> {
    if !text.contains('$') { return Ok(text.to_string()); }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '$' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        if chars.get(i + 1) == Some(&'{') {
            // Cari kurung tutup seimbang.
            let mut depth = 1;
            let mut j = i + 2;
            while j < chars.len() && depth > 0 {
                match chars[j] {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            if depth != 0 {
                return Err(format!(
                    "baris {}: ${{...}} tanpa kurung tutup", line));
            }
            let expr: String = chars[i + 2..j - 1].iter().collect();
            out.push_str(&fmt_num(eval_expr(&expr, vars, line)?));
            i = j;
        } else {
            let start = i + 1;
            let mut j = start;
            while j < chars.len()
                && (chars[j].is_alphanumeric() || chars[j] == '_') {
                j += 1;
            }
            if j == start {
                out.push('$');
                i += 1;
                continue;
            }
            let name: String = chars[start..j].iter().collect();
            let v = vars.get(&name).ok_or_else(|| format!(
                "baris {}: variabel '${}' tidak dikenal",
                line, name))?;
            out.push_str(&fmt_num(*v));
            i = j;
        }
    }
    Ok(out)
}

/// Ekspansi script: hasil daftar (nomor baris asal, teks baris
/// siap eksekusi). Batas total baris hasil mencegah loop raksasa
/// meledakkan memori.
pub fn expand_script(src: &str)
    -> Result<Vec<(usize, String)>, String> {
    let lines: Vec<(usize, String)> = src.lines().enumerate()
        .map(|(i, l)| (i + 1, l.to_string())).collect();
    let mut vars = Vars::new();
    let mut out = Vec::new();
    expand_block(&lines, &mut vars, &mut out, 0)?;
    Ok(out)
}

fn expand_block(lines: &[(usize, String)], vars: &mut Vars,
                out: &mut Vec<(usize, String)>, depth: usize)
    -> Result<(), String> {
    if depth > 16 {
        return Err("loop .sculpt bersarang terlalu dalam (>16)"
            .into());
    }
    let mut i = 0;
    while i < lines.len() {
        if out.len() > 200_000 {
            return Err("hasil ekspansi loop .sculpt melebihi \
                        200000 baris".into());
        }
        let (line, raw) = &lines[i];
        let text = raw.split('#').next().unwrap_or("").trim();
        let tok: Vec<&str> = text.split_whitespace().collect();
        match tok.first().copied() {
            Some("let") => {
                // let nama = ekspresi | let nama ekspresi
                let name = tok.get(1).copied().ok_or_else(|| format!(
                    "baris {}: let butuh nama variabel", line))?;
                let rest = text[text.find(name).unwrap()
                    + name.len()..].trim()
                    .trim_start_matches('=').trim();
                if rest.is_empty() {
                    return Err(format!(
                        "baris {}: let {} butuh nilai", line, name));
                }
                let v = eval_expr(rest, vars, *line)?;
                vars.insert(name.to_string(), v);
                i += 1;
            }
            Some("for") | Some("repeat") => {
                let is_for = tok[0] == "for";
                let end_cmd = if is_for { "endfor" } else { "endrepeat" };
                // Cari penutup selevel (hitung sarang sejenis).
                let mut nest = 1;
                let mut j = i + 1;
                while j < lines.len() {
                    let t = lines[j].1.split('#').next()
                        .unwrap_or("").trim();
                    let first = t.split_whitespace().next()
                        .unwrap_or("");
                    if first == tok[0] { nest += 1; }
                    if first == end_cmd {
                        nest -= 1;
                        if nest == 0 { break; }
                    }
                    j += 1;
                }
                if j >= lines.len() {
                    return Err(format!(
                        "baris {}: {} tanpa {}", line, tok[0],
                        end_cmd));
                }
                let body = &lines[i + 1..j];
                let (var_name, values) = if is_for {
                    // for i in a..b | a..=b [step s]
                    let var = tok.get(1).copied().ok_or_else(||
                        format!("baris {}: for butuh nama variabel",
                                line))?.to_string();
                    if tok.get(2).copied() != Some("in") {
                        return Err(format!(
                            "baris {}: format for: for <var> in \
                             <a>..<b> [step s]", line));
                    }
                    let range = tok.get(3).copied().ok_or_else(||
                        format!("baris {}: for butuh rentang a..b",
                                line))?;
                    let (a_s, b_s, inclusive) =
                        if let Some((a, b)) = range.split_once("..=") {
                            (a, b, true)
                        } else if let Some((a, b)) =
                            range.split_once("..") {
                            (a, b, false)
                        } else {
                            return Err(format!(
                                "baris {}: rentang for '{}' tidak \
                                 valid (a..b atau a..=b)",
                                line, range));
                        };
                    let a = eval_expr(&substitute(a_s, vars, *line)?,
                                      vars, *line)?;
                    let b = eval_expr(&substitute(b_s, vars, *line)?,
                                      vars, *line)?;
                    let step = if tok.get(4).copied() == Some("step") {
                        eval_expr(tok.get(5).copied().unwrap_or("1"),
                                  vars, *line)?
                    } else { 1.0 };
                    if step == 0.0 {
                        return Err(format!(
                            "baris {}: step for tidak boleh 0", line));
                    }
                    let mut vals = Vec::new();
                    let mut v = a;
                    loop {
                        let inside = if step > 0.0 {
                            if inclusive { v <= b + 1e-9 }
                            else { v < b - 1e-9 || (v - b).abs() < 0.0 }
                        } else if inclusive { v >= b - 1e-9 }
                        else { v > b + 1e-9 };
                        // Eksklusif: berhenti sebelum mencapai b.
                        let inside = if !inclusive && step > 0.0 {
                            v < b - 1e-9
                        } else { inside };
                        if !inside { break; }
                        vals.push(v);
                        v += step;
                        if vals.len() > 100_000 {
                            return Err(format!(
                                "baris {}: loop for melebihi \
                                 100000 iterasi", line));
                        }
                    }
                    (var, vals)
                } else {
                    // repeat n [as i]
                    let n = eval_expr(
                        &substitute(tok.get(1).copied().unwrap_or(""),
                                    vars, *line)?, vars, *line)?;
                    if n < 0.0 || n > 100_000.0 {
                        return Err(format!(
                            "baris {}: repeat {} di luar 0..100000",
                            line, n));
                    }
                    let var = if tok.get(2).copied() == Some("as") {
                        tok.get(3).copied().unwrap_or("i").to_string()
                    } else { "i".to_string() };
                    (var, (0..n as usize).map(|k| k as f64).collect())
                };
                let saved = vars.get(&var_name).copied();
                for v in values {
                    vars.insert(var_name.clone(), v);
                    expand_block(body, vars, out, depth + 1)?;
                }
                match saved {
                    Some(old) => { vars.insert(var_name, old); }
                    None => { vars.remove(&var_name); }
                }
                i = j + 1;
            }
            Some("endfor") | Some("endrepeat") => {
                return Err(format!(
                    "baris {}: {} tanpa pembuka", line, tok[0]));
            }
            _ => {
                out.push((*line, substitute(raw, vars, *line)?));
                i += 1;
            }
        }
    }
    Ok(())
}
