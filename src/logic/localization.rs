use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

type Dictionary = BTreeMap<String, String>;

const CODES: [&str; 3] = ["en", "ru", "uk"];
const SOURCES: [&str; 3] = [
    include_str!("../../resources/locales/en.json"),
    include_str!("../../resources/locales/ru.json"),
    include_str!("../../resources/locales/uk.json"),
];

static CURRENT_LANGUAGE: AtomicUsize = AtomicUsize::new(0);
static UNKNOWN_KEYS: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());

fn dictionaries() -> &'static [Dictionary; 3] {
    static VALUES: OnceLock<[Dictionary; 3]> = OnceLock::new();
    VALUES.get_or_init(|| {
        SOURCES.map(|source| {
            serde_json::from_str(source).expect("embedded locale must be a JSON object of strings")
        })
    })
}

fn unknown_key(key: &str) -> &'static str {
    let mut keys = UNKNOWN_KEYS.lock().unwrap();
    if let Some(known) = keys.get(key) {
        return known;
    }
    let leaked: &'static str = Box::leak(key.to_string().into_boxed_str());
    keys.insert(leaked);
    leaked
}

pub fn tr(key: &str) -> &'static str {
    let values = dictionaries();
    values[language_index()]
        .get(key)
        .or_else(|| values[0].get(key))
        .map(String::as_str)
        .unwrap_or_else(|| unknown_key(key))
}

pub fn tr_value(key: &str, value: &str) -> String {
    tr(key).replacen("{value}", value, 1)
}

pub fn set_language(code: &str) {
    let index = CODES.iter().position(|known| *known == code).unwrap_or(0);
    CURRENT_LANGUAGE.store(index, Ordering::SeqCst);
}

pub fn language_code() -> &'static str {
    CODES[language_index()]
}

pub fn language_index() -> usize {
    CURRENT_LANGUAGE.load(Ordering::SeqCst)
}
