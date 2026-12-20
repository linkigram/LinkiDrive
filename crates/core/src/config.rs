// Build-time application identity. Never send these values through the webview.
pub fn credentials() -> Option<(i32, &'static str)> {
    parse(
        option_env!("TELEGRAM_API_ID")?,
        option_env!("TELEGRAM_API_HASH")?,
    )
}
fn parse(id: &str, hash: &'static str) -> Option<(i32, &'static str)> {
    let id = id.trim().parse::<i32>().ok()?;
    let hash = hash.trim();
    (id > 0 && hash.len() == 32 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        .then_some((id, hash))
}
#[test]
fn rejects_partial_configuration() {
    assert!(parse("1", "").is_none());
    assert!(parse("0", "").is_none());
    assert!(parse("invalid", "").is_none());
}
