//! Лёгкий консольный лог операций приложения (stderr, префикс [HF-GUI]).

/// Вывести одну строку-лог операции в консоль (stderr).
pub fn op(tag: &str, msg: &str) {
    eprintln!("[HF-GUI] {tag:<9} {msg}");
}
