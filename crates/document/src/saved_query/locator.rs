use crate::record::checked_text;
use crate::sheet_object_id::is_within;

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

    let Some((scheme, rest)) = address.split_once(':') else {
        return false;
    };

    let is_scheme = scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"+-.".contains(&byte));
    if !is_scheme {
        return false;
    }

    let is_web = ["http", "https", "ws", "wss", "ftp"]
        .iter()
        .any(|web| scheme.eq_ignore_ascii_case(web));
    let ends_host = |character| matches!(character, '/' | '?' | '#') || is_web && character == '\\';

    let host = if is_web {
        rest.trim_start_matches(['/', '\\'])
    } else {
        rest.strip_prefix("//").unwrap_or_default()
    };

    host.split(ends_host)
        .next()
        .unwrap_or_default()
        .contains('@')
}
