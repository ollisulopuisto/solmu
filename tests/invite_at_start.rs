//! A group invite link opens on WhatsApp Web. The invite's own page hands it
//! back to the program that opens such links, which can be Solmu itself.

const CODE: &str = "AbCdEf1234567890XyZ";

/// The start of the program cannot run here, so this reads what it does with
/// the link: the address of the invite's own page has no place in it.
#[test]
fn a_start_with_an_invite_link_does_not_open_the_invites_own_page() {
    let start = include_str!("../src/main.rs").replace("\r\n", "\n");
    let (program, _) = start.split_once("\n#[cfg(test)]\nmod ").unwrap();
    assert!(program.contains("group_invite_code"), "it reads the link");
    let own = program
        .lines()
        .filter(|line| line.contains("https://chat.whatsapp.com/"))
        .collect::<Vec<_>>();
    assert_eq!(own, Vec::<&str>::new(), "a running copy opens another page");
}

#[test]
fn a_link_from_outside_goes_to_whatsapp_web() {
    let page = solmu::safety::group_invite_page(&format!("whatsapp://chat/?code={CODE}"));
    let web = format!("https://web.whatsapp.com/accept?code={CODE}");
    assert_eq!(page, Some(web));
}
