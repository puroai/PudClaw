use super::ProviderConfig;

#[test]
fn trims_trailing_slash_from_base_url() {
    let config = ProviderConfig::new("key", "model")
        .unwrap()
        .with_base_url("https://example.com/v1/")
        .unwrap();

    assert_eq!(config.base_url, "https://example.com/v1");
    assert_eq!(
        config.chat_completions_url(),
        "https://example.com/v1/chat/completions"
    );
}
