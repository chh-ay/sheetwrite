use super::WebAddress;

#[test]
fn web_addresses_that_open_a_page_or_a_mail_are_accepted() {
    for address in [
        "https://example.com",
        "HTTP://example.com:8080/a?b=c#d",
        "https://example.com/a@b",
        "https://example.com/100%25",
        "https://example.com/?q=50%+discount",
        "https://example.com/?q=100%+cotton",
        // Browsers end the host at the backslash, so this opens example.com.
        "https://example.com\\@evil.example",
        "https://[::1]/",
        "mailto:zoe@example.com?subject=Hi",
    ] {
        assert!(WebAddress::new(address).is_some(), "{address}");
    }
}

#[test]
fn web_addresses_that_run_code_or_hide_something_are_refused() {
    let too_long = format!("https://example.com/{}", "a".repeat(2_048));
    for address in [
        "",
        "example.com",
        "javascript:alert(1)",
        "file:///etc/passwd",
        "https:example.com",
        "https:///example.com",
        "https://",
        "https://user:secret@example.com",
        "https://example.com@evil.example",
        " https://example.com",
        "https://example.com/\n",
        "https://example.com/%0d%0aSet-Cookie",
        "https://example.com/%7F",
        "mailto:",
        "mailto:?subject=Hi",
        "mailto://example.com",
        "mailto:zoe@example.com#x",
        "mailto:zoe @example.com",
        too_long.as_str(),
    ] {
        assert_eq!(WebAddress::new(address), None, "{address}");
    }
}
