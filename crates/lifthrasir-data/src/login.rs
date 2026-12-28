//! Cold desktop login dependencies shared by the publisher and the desktop host.

/// Sorted, normalized `ro://` paths the startup catalogs, cursors, menu background and login
/// scene read from the source pak. Publisher-generated assets are not listed.
///
/// The desktop app's `cold_login_paths_are_bootstrapped` test traces the real startup and
/// fails when this list is out of date.
pub const LOGIN_PATHS: &[&str] = &[
    "fonts/cinzel.ttf",
    "fonts/manrope.ttf",
    "main_bg.jpg",
    "maps/aliases.ron",
    "ron/accessory_data.ron",
    "ron/effects.ron",
    "ron/item_data.ron",
    "ron/job_data.ron",
    "ron/pet_data.ron",
    "ron/quest_data.ron",
    "ron/random_option_data.ron",
    "ron/skill_data.ron",
    "ron/status_icons.ron",
    "ron/weapon_data.ron",
    "textures/ui/cursors/cursor_add.png",
    "textures/ui/cursors/cursor_attack.png",
    "textures/ui/cursors/cursor_default.png",
    "textures/ui/cursors/cursor_impossible.png",
    "textures/ui/cursors/cursor_talk.png",
    "ui/icons/apple.svg",
    "ui/icons/gear.svg",
    "ui/icons/google.svg",
    "ui/primitives/button/button_normal.png",
    "ui/primitives/button/button_primary.png",
    "ui/primitives/control/checkbox_off.png",
    "ui/primitives/decor/divider_diamond.png",
    "ui/primitives/decor/divider_line.png",
    "ui/primitives/panel/input_normal.png",
    "ui/primitives/window/window_titled.png",
];
