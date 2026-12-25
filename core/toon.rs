//! Compact AXI TOON serializer (matches `omarchy-automation`'s low-token wire format).

use serde_json::Value;

fn quote_if_needed(s: &str) -> String {
    if s.is_empty()
        || s.trim() != s
        || s.chars()
            .any(|c| matches!(c, ',' | ':' | '"' | '\\' | '#' | '[' | ']' | '{' | '}' | '\n' | '\r' | '\t'))
    {
        serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\""))
    } else {
        s.to_string()
    }
}

fn scalar(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => quote_if_needed(s),
        _ => serde_json::to_string(v).unwrap_or_default(),
    }
}

fn write_value(out: &mut String, key: &str, v: &Value, indent: usize) {
    let pad = " ".repeat(indent);
    match v {
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str(&format!("{pad}{key}: {{}}\n"));
                return;
            }
            out.push_str(&format!("{pad}{key}:\n"));
            for (k, val) in map {
                write_value(out, k, val, indent + 2);
            }
        }
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str(&format!("{pad}{key}: []\n"));
                return;
            }
            let all_objects = items.iter().all(|it| it.is_object());
            if all_objects {
                let mut cols: Vec<String> = Vec::new();
                for it in items {
                    if let Some(obj) = it.as_object() {
                        for k in obj.keys() {
                            if !cols.contains(k) {
                                cols.push(k.clone());
                            }
                        }
                    }
                }
                out.push_str(&format!("{pad}{key}[{}]{{{}}}:\n", items.len(), cols.join(",")));
                for it in items {
                    let obj = it.as_object().unwrap();
                    let row: Vec<String> = cols
                        .iter()
                        .map(|c| obj.get(c).map(scalar).unwrap_or_else(|| "null".into()))
                        .collect();
                    out.push_str(&format!("{pad}  {}\n", row.join(",")));
                }
            } else {
                out.push_str(&format!("{pad}{key}[{}]:\n", items.len()));
                for it in items {
                    out.push_str(&format!("{pad}  - {}\n", scalar(it)));
                }
            }
        }
        Value::String(s) if s.contains('\n') => {
            out.push_str(&format!("{pad}{key}: |\n"));
            for line in s.lines() {
                out.push_str(&format!("{pad}  {line}\n"));
            }
        }
        _ => out.push_str(&format!("{pad}{key}: {}\n", scalar(v))),
    }
}

pub fn format_toon(value: &Value, helps: &[&str]) -> String {
    let mut out = String::new();
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                write_value(&mut out, k, v, 0);
            }
        }
        other => write_value(&mut out, "result", other, 0),
    }
    if !helps.is_empty() {
        out.push_str(&format!("help[{}]:\n", helps.len()));
        for h in helps {
            out.push_str(&format!("  - {}\n", quote_if_needed(h)));
        }
    }
    out
}

pub fn emit_error(message: &str, code: &str, help: Option<&str>, as_json: bool) {
    if as_json {
        let mut obj = serde_json::json!({ "error": message, "code": code });
        if let Some(h) = help {
            obj["help"] = Value::String(h.to_string());
        }
        println!("{}", serde_json::to_string(&obj).unwrap_or_default());
    } else {
        println!("error: {message}\ncode: {code}");
        if let Some(h) = help {
            println!("help: {h}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_tabular_arrays_and_scalars() {
        let val = serde_json::json!({
            "count": 2,
            "workers": [
                {"id": "a", "status": "working"},
                {"id": "b", "status": "idle"}
            ]
        });
        let s = format_toon(&val, &["Run `vayu swarm ls`"]);
        assert!(s.contains("count: 2"));
        assert!(s.contains("workers[2]{id,status}:"));
        assert!(s.contains("  a,working"));
        assert!(s.contains("help[1]:"));
    }
}
