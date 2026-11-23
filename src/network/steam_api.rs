pub use crate::network::profile_transport::{cancel_requests, fetch_profile_xml};

const STEAM64_BASE: u64 = 76561197960265728;

pub fn steam3_to_64(steam3_id: &str) -> u64 {
    if steam3_id.is_empty() || !steam3_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return 0;
    }
    match steam3_id.parse::<u32>() {
        Ok(account) if account != 0 => STEAM64_BASE + u64::from(account),
        _ => 0,
    }
}

fn decode_xml_entities(text: &str) -> String {
    const ENTITIES: [(&str, &str); 5] = [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&apos;", "'"),
        ("&amp;", "&"),
    ];
    let mut decoded = text.to_string();
    for (from, to) in ENTITIES {
        decoded = decoded.replace(from, to);
    }
    decoded
}

pub fn extract_tag(xml: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let Some(start) = xml.find(&open) else {
        return String::new();
    };
    let body = &xml[start + open.len()..];
    let Some(end) = body.find(&close) else {
        return String::new();
    };
    let raw = body[..end].replacen("<![CDATA[", "", 1).replacen("]]>", "", 1);
    decode_xml_entities(raw.trim_matches([' ', '\n', '\r']))
}
