//! What an e-mail link in a message hands to the mail program.

use solmu::safety::external_url;

#[test]
fn a_mail_link_keeps_whom_to_write_and_what() {
    let link = "mailto:info@example.com?subject=Hello%20there&body=First%0ASecond&cc=a@example.com";
    let opened = external_url("mailto:info@example.com?subject=Hello%20there&cc=a@example.com");
    assert_eq!(
        opened.as_deref(),
        Some("mailto:info@example.com?subject=Hello%20there&cc=a@example.com")
    );
    // A line break in the text is refused, as it was before.
    assert_eq!(external_url(link), None);
}

#[test]
fn a_mail_link_leaves_every_other_field_out() {
    for (link, opened) in [
        (
            "mailto:info@example.com?subject=Hello&x-field=other",
            "mailto:info@example.com?subject=Hello",
        ),
        (
            "mailto:info@example.com?X-Field=other&Subject=Hello",
            "mailto:info@example.com?Subject=Hello",
        ),
        (
            "mailto:info@example.com?x-field=other",
            "mailto:info@example.com",
        ),
    ] {
        assert_eq!(external_url(link).as_deref(), Some(opened), "{link}");
    }
}
