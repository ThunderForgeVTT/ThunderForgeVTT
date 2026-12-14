use super::*;

#[test]
fn switched_off_refuses_everyone() {
    assert_eq!(decide(false, false), Err(Refusal::SwitchedOff));
    assert_eq!(decide(false, true), Err(Refusal::SwitchedOff));
}

#[test]
fn a_disabled_account_is_refused() {
    assert_eq!(decide(true, true), Err(Refusal::AccountDisabled));
}

#[test]
fn otherwise_a_person_may_connect() {
    assert_eq!(decide(true, false), Ok(()));
}

#[test]
fn refusals_have_words() {
    for refusal in [Refusal::SwitchedOff, Refusal::AccountDisabled] {
        assert!(!refusal.message().is_empty());
    }
}
