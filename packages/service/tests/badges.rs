use astral_service::badges::{Earned, badges_of, icon_of};
use astral_service::roles::{Contribution, Standing};

#[test]
fn nothing_earned_gives_no_badges() {
    assert!(badges_of(Earned::default()).is_empty());
}

#[test]
fn badges_follow_the_linked_role_standing() {
    let standing = Standing {
        contribution: Contribution::Outside,
        sponsor: true,
        answers: 0,
    };
    let ids: Vec<&str> = badges_of(Earned::from(standing))
        .iter()
        .map(|badge| badge.id)
        .collect();
    assert_eq!(ids, ["sponsor", "contributor"]);
}

#[test]
fn every_badge_has_an_icon() {
    let all = Earned {
        sponsor: true,
        contributor: true,
        addon_developer: true,
    };
    for badge in badges_of(all) {
        let name = badge.icon.rsplit('/').next().unwrap_or_default();
        assert!(
            icon_of(name).is_some_and(|bytes| bytes.starts_with(b"\x89PNG")),
            "{name}"
        );
    }
    assert!(icon_of("../secret").is_none());
}
