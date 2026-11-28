use super::{Cli, unknown_verb, verb_shaped};
use clap::Parser;

fn asked(args: &[&str]) -> Option<String> {
    let mut line = vec!["magi"];
    line.extend_from_slice(args);
    let cli = Cli::try_parse_from(line).expect("parses");
    unknown_verb(&cli).map(str::to_owned)
}

#[test]
fn a_bare_verb_shaped_word_is_a_verb() {
    assert_eq!(asked(&["no-such-verb"]).as_deref(), Some("no-such-verb"));
}

#[test]
fn the_encoding_flags_do_not_make_it_a_prompt() {
    assert_eq!(asked(&["nope", "--json"]).as_deref(), Some("nope"));
    assert_eq!(asked(&["nope", "--cbor"]).as_deref(), Some("nope"));
}

#[test]
fn attach_and_print_do_not_go_together() {
    assert!(Cli::try_parse_from(["magi", "--attach", "psi", "-p", "hi"]).is_err());
    assert!(Cli::try_parse_from(["magi", "--attach", "psi"]).is_ok());
}

#[test]
fn a_named_run_is_resumed_over_the_newest() {
    assert_eq!(super::resuming(false, None), None);
    assert_eq!(super::resuming(true, None), Some(None));
    let named = Some("delta-rho-1".to_owned());
    assert_eq!(super::resuming(true, named.clone()), Some(named));
}

#[test]
fn a_sentence_is_a_prompt() {
    assert_eq!(asked(&["fix the bug"]), None);
    assert_eq!(asked(&["Refactor"]), None, "a capital is prose");
    assert_eq!(asked(&["why?"]), None, "punctuation is prose");
}

#[test]
fn naming_a_prompt_keeps_it_a_prompt() {
    assert_eq!(asked(&["-p", "refactor"]), None);
}

#[test]
fn a_word_beside_a_session_flag_is_a_prompt() {
    assert_eq!(asked(&["-r", "continue"]), None);
    assert_eq!(asked(&["--role", "scout", "look"]), None);
    assert_eq!(asked(&["--headless", "go"]), None);
}

#[test]
fn nothing_at_all_is_a_session_rather_than_a_verb() {
    assert_eq!(asked(&[]), None);
}

#[test]
fn a_verb_is_lowercase_with_single_inner_hyphens() {
    assert!(verb_shaped("verbs") && verb_shaped("fake-host") && verb_shaped("sha256"));
    assert!(!verb_shaped("-lead") && !verb_shaped("trail-"));
    assert!(!verb_shaped("two--hyphens") && !verb_shaped("has space"));
}
