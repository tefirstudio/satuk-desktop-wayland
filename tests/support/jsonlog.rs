use serde_json::Value;

pub fn parse(line: &str) -> Option<Value> {
    serde_json::from_str(line.trim()).ok()
}

pub fn event_of(line: &str) -> Option<String> {
    parse(line).and_then(|value| {
        value
            .get("event")
            .and_then(|name| name.as_str().map(String::from))
    })
}

pub fn matching(lines: &[String], event: &str) -> Vec<Value> {
    lines
        .iter()
        .filter(|line| event_of(line).as_deref() == Some(event))
        .filter_map(|line| parse(line))
        .collect()
}
