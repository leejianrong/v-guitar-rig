//! A board as the host hands it over: the JSON list of slots that board files and presets share.

use crate::chain::Slot;
use serde_json::Value;
use std::collections::HashMap;

/// Parse `[{"id", "module", "bypass", "params": {name: number}}]`. `bypass` and `params` may be left out.
pub fn parse_slots(json: &str) -> Result<Vec<Slot>, String> {
    let v: Value =
        serde_json::from_str(json).map_err(|e| format!("board is not valid JSON: {e}"))?;
    let list = v.as_array().ok_or("board must be a JSON array of slots")?;
    list.iter()
        .enumerate()
        .map(|(i, s)| {
            let text = |k: &str| {
                s[k].as_str()
                    .map(str::to_string)
                    .ok_or(format!("slot {i} needs a string \"{k}\""))
            };
            let mut params = HashMap::new();
            if let Some(o) = s.get("params").and_then(Value::as_object) {
                for (k, v) in o {
                    let n = v
                        .as_f64()
                        .ok_or(format!("slot {i} param \"{k}\" is not a number"))?;
                    params.insert(k.clone(), n);
                }
            }
            Ok(Slot {
                id: text("id")?,
                module: text("module")?,
                bypass: s["bypass"].as_bool().unwrap_or(false),
                params,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_slot_with_defaults_left_out() {
        let s = parse_slots(r#"[{"id":"a","module":"gain@1","params":{"level":0.5}}]"#).unwrap();
        assert_eq!(s.len(), 1);
        assert!(!s[0].bypass);
        assert_eq!(s[0].params["level"], 0.5);
    }

    #[test]
    fn says_what_is_wrong() {
        assert!(parse_slots("{}").unwrap_err().contains("array of slots"));
        assert!(parse_slots(r#"[{"id":"a"}]"#)
            .unwrap_err()
            .contains("\"module\""));
        assert!(parse_slots("[").unwrap_err().contains("valid JSON"));
    }
}
