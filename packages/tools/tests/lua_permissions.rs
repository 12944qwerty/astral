use astral_tools::lua_permissions::{missing_permissions, parse_map};
use std::collections::BTreeSet;

#[test]
fn calls_need_their_declared_permission() {
    let map = parse_map("[permissions]\n\"astral.ui.toast\" = \"ui.toasts\"\n\"astral.discord.guild\" = \"discord.guilds\"\n").unwrap();
    let declared: BTreeSet<String> = ["ui.toasts".to_owned()].into();
    let source =
        "astral.ui.toast('hi')\nlocal guild = astral.discord.guild\nastral.ui.toast_update()\n";
    let missing = missing_permissions(&map, &declared, source);
    assert_eq!(
        missing.into_iter().collect::<Vec<_>>(),
        vec![(
            "astral.discord.guild".to_owned(),
            "discord.guilds".to_owned()
        )]
    );
}
