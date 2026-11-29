//! Preserve source offsets by masking comments before validating the JSON.
use std::collections::BTreeMap;
use std::ops::Range;

use serde_json::Value;

fn string_end(bytes: &[u8], mut index: usize) -> usize {
    index += 1;
    while index < bytes.len() {
        match bytes[index] {
            b'"' => return index + 1,
            b'\\' => index += 2,
            _ => index += 1,
        }
    }
    bytes.len()
}

fn mask(source: &str, comments: bool) -> Result<Vec<u8>, String> {
    let bytes = source.as_bytes();
    let mut masked = bytes.to_vec();
    let mut i = 0;
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        masked[..3].fill(b' ');
        i = 3;
    }
    while comments && i < bytes.len() {
        let start = i;
        match bytes.get(i..i + 2) {
            _ if bytes[i] == b'"' => {
                i = string_end(bytes, i);
                continue;
            }
            Some(b"//") => {
                i += 2;
                while i < bytes.len() && !matches!(bytes[i], b'\r' | b'\n') {
                    i += 1;
                }
            }
            Some(b"/*") => {
                i += 2;
                while i + 1 < bytes.len() && &bytes[i..i + 2] != b"*/" {
                    i += 1;
                }
                if i + 1 >= bytes.len() {
                    return Err("Unterminated block comment".into());
                }
                i += 2;
            }
            _ => {
                i += 1;
                continue;
            }
        }
        for byte in &mut masked[start..i] {
            if !matches!(*byte, b'\r' | b'\n') {
                *byte = b' ';
            }
        }
    }
    Ok(masked)
}

pub fn parse(source: &str, comments: bool) -> Result<Value, String> {
    crate::import::parse(&mask(source, comments)?).map_err(|error| error.to_string())
}

enum Patch {
    Value(Value),
    Object(BTreeMap<String, Patch>),
}

fn insert(fields: &mut BTreeMap<String, Patch>, path: &str, value: Value) {
    if let Some((name, rest)) = path.split_once('.') {
        let parent = fields
            .entry(name.into())
            .or_insert_with(|| Patch::Object(BTreeMap::new()));
        if let Patch::Object(children) = parent {
            insert(children, rest, value);
        }
    } else {
        fields.insert(path.into(), Patch::Value(value));
    }
}

fn render_patch(patch: Patch, source: &str, comments: bool) -> Result<String, String> {
    match patch {
        Patch::Value(value) => Ok(value.to_string()),
        Patch::Object(children) => edit_object(source, comments, children),
    }
}

pub fn edit(
    source: &str,
    comments: bool,
    changes: BTreeMap<String, Value>,
) -> Result<String, String> {
    let mut fields = BTreeMap::new();
    for (path, value) in changes {
        insert(&mut fields, &path, value);
    }
    let result = edit_object(source, comments, fields)?;
    let result = result.replace("\r\n", "\n").replace('\r', "\n");
    Ok(result.trim_end_matches('\n').replace('\n', "\r\n") + "\r\n")
}

fn edit_object(
    source: &str,
    comments: bool,
    mut changes: BTreeMap<String, Patch>,
) -> Result<String, String> {
    let bytes = mask(source, comments)?;
    let skip = |mut i: usize| {
        while bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        i
    };

    // The caller already parsed a validated top-level object. JSON value
    // boundaries come from serde, so nested objects and strings are handled.
    let opening = skip(0);
    if bytes[opening] != b'{' {
        return Err("Expected a configuration object".into());
    }
    let mut insertion = opening + 1;
    let mut cursor = skip(insertion);
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    while bytes[cursor] != b'}' {
        let end = string_end(&bytes, cursor);
        let key: String = serde_json::from_slice(&bytes[cursor..end]).map_err(|e| e.to_string())?;
        let start = skip(skip(end) + 1);
        let mut stream = serde_json::Deserializer::from_slice(&bytes[start..]).into_iter::<Value>();
        let _value = stream
            .next()
            .ok_or("Missing configuration value")?
            .map_err(|e| e.to_string())?;
        insertion = start + stream.byte_offset();
        if let Some(value) = changes.remove(&key) {
            edits.push((
                start..insertion,
                render_patch(value, &source[start..insertion], comments)?,
            ));
        }
        cursor = skip(insertion);
        if bytes[cursor] == b',' {
            cursor = skip(cursor + 1);
        }
    }

    if !changes.is_empty() {
        let mut added = String::new();
        if insertion > opening + 1 {
            added.push(',');
        }
        for (index, (key, value)) in changes.into_iter().enumerate() {
            if index != 0 {
                added.push(',');
            }
            let value = render_patch(value, "{}", comments)?;
            added.push_str(&format!("\n  {}: {value}", Value::String(key)));
        }
        added.push('\n');
        edits.push((insertion..insertion, added));
    }
    let mut result = source.to_owned();
    for (range, replacement) in edits.into_iter().rev() {
        result.replace_range(range, &replacement);
    }
    Ok(result)
}
