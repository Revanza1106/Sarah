use regex::Regex;
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ValidationError(String);

pub fn validate(args: &Value, schema: &Value) -> Result<(), ValidationError> {
    let obj = args
        .as_object()
        .ok_or_else(|| ValidationError("argumen harus berupa objek".into()))?;

    let props = schema.get("properties").and_then(|p| p.as_object());

    if let Some(props) = props {
        for key in obj.keys() {
            if !props.contains_key(key) {
                return Err(ValidationError(format!("properti tidak dikenal: {key}")));
            }
        }
    }

    if let Some(required) = schema.get("required").and_then(|r| r.as_array()) {
        for item in required {
            if let Some(name) = item.as_str() {
                if !obj.contains_key(name) || obj[name].is_null() {
                    return Err(ValidationError(format!("properti wajib hilang: {name}")));
                }
            }
        }
    }

    if let Some(props) = props {
        for (key, value) in obj {
            if value.is_null() {
                continue;
            }
            let spec = match props.get(key) {
                Some(s) => s,
                None => continue,
            };
            check_one(key, value, spec)?;
        }
    }

    Ok(())
}

fn check_one(key: &str, value: &Value, spec: &Value) -> Result<(), ValidationError> {
    if let Some(expected) = spec.get("type").and_then(|t| t.as_str()) {
        let ok = match expected {
            "string" => value.is_string(),
            "integer" => value.is_i64() || value.is_u64(),
            "number" => value.is_number(),
            "boolean" => value.is_boolean(),
            "array" => value.is_array(),
            "object" => value.is_object(),
            _ => true,
        };
        if !ok {
            return Err(ValidationError(format!(
                "{key} harus bertipe {expected}"
            )));
        }
    }

    if let Some(options) = spec.get("enum").and_then(|e| e.as_array()) {
        if !options.contains(value) {
            let allowed: Vec<String> = options.iter().map(render).collect();
            return Err(ValidationError(format!(
                "{key} harus salah satu dari: {}",
                allowed.join(", ")
            )));
        }
    }

    if let Some(text) = value.as_str() {
        if let Some(pattern) = spec.get("pattern").and_then(|p| p.as_str()) {
            let re = Regex::new(pattern).map_err(|e| {
                ValidationError(format!("pattern pada {key} tidak valid: {e}"))
            })?;
            if !re.is_match(text) {
                return Err(ValidationError(format!("{key} tidak sesuai format")));
            }
        }
        if let Some(max) = spec.get("maxLength").and_then(|m| m.as_u64()) {
            if text.chars().count() as u64 > max {
                return Err(ValidationError(format!("{key} melebihi {max} karakter")));
            }
        }
        if let Some(min) = spec.get("minLength").and_then(|m| m.as_u64()) {
            if (text.chars().count() as u64) < min {
                return Err(ValidationError(format!("{key} kurang dari {min} karakter")));
            }
        }
    }

    if let Some(num) = value.as_f64() {
        if let Some(min) = spec.get("minimum").and_then(|m| m.as_f64()) {
            if num < min {
                return Err(ValidationError(format!("{key} tidak boleh kurang dari {min}")));
            }
        }
        if let Some(max) = spec.get("maximum").and_then(|m| m.as_f64()) {
            if num > max {
                return Err(ValidationError(format!("{key} tidak boleh lebih dari {max}")));
            }
        }
    }

    if let (Some(items), Some(item_spec)) = (value.as_array(), spec.get("items")) {
        for (i, item) in items.iter().enumerate() {
            check_one(&format!("{key}[{i}]"), item, item_spec)?;
        }
    }

    Ok(())
}

fn render(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "status": { "type": "string", "enum": ["online", "offline"] },
                "id": { "type": "string", "pattern": "^[a-z0-9]{1,8}$" },
                "q": { "type": "string", "maxLength": 50 }
            }
        })
    }

    #[test]
    fn menerima_argumen_valid() {
        assert!(validate(&json!({ "status": "offline" }), &schema()).is_ok());
    }

    #[test]
    fn menolak_enum_di_luar_daftar() {
        assert!(validate(&json!({ "status": "rusak" }), &schema()).is_err());
    }

    #[test]
    fn menolak_properti_siluman() {
        assert!(validate(&json!({ "drop_table": "devices" }), &schema()).is_err());
    }

    #[test]
    fn menolak_id_di_luar_format() {
        assert!(validate(&json!({ "id": "../etc/passwd" }), &schema()).is_err());
    }

    #[test]
    fn menolak_tipe_salah() {
        assert!(validate(&json!({ "q": 12 }), &schema()).is_err());
    }
}
