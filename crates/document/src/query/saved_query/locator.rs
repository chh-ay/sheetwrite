use crate::record::checked_text;
use crate::record::text_length::is_within;

const LOCATOR_UNITS_MAX: usize = 8_192;

checked_text! {
    /// Where the host finds the data, such as a web address or a file name. It
    /// is saved in the workbook, so it can't name a user or a password.
    PublicLocator: |locator: &str| {
        !locator.is_empty() && is_within(locator, LOCATOR_UNITS_MAX) && !names_a_user(locator)
    }
}

/// Reads the address as a browser does: it drops line breaks and tabs, and
/// after `http:` it takes any number of slashes, also backslashes.
fn names_a_user(locator: &str) -> bool {
    let address: String = locator
        .trim_matches(|character: char| character <= ' ')
        .chars()
        .filter(|character| !matches!(character, '\t' | '\n' | '\r'))
        .collect();

    let web_schemes = ["http", "https", "ws", "wss", "ftp"];
    let after_web_scheme = address.split_once(':').and_then(|(scheme, rest)| {
        let is_web = |web: &&str| scheme.eq_ignore_ascii_case(web);
        web_schemes.iter().any(is_web).then_some(rest)
    });

    if let Some(rest) = after_web_scheme {
        let host = rest.trim_start_matches(['/', '\\']);
        return has_at_sign_before(host, &['/', '\\', '?', '#']);
    }

    // `//host`, `sftp://host` or `jdbc:postgresql://host`
    address.split_once("//").is_some_and(|(schemes, host)| {
        let starts_an_address = schemes.is_empty()
            || schemes.ends_with(':') && !schemes.contains(['/', '\\', '?', '#']);

        starts_an_address && has_at_sign_before(host, &['/', '?', '#'])
    })
}

fn has_at_sign_before(host: &str, ends: &[char]) -> bool {
    host.split(ends).next().unwrap_or_default().contains('@')
}
