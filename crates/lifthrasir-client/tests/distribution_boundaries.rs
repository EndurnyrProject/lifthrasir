//! Portable distribution must not pull in the renderer or native game code.

use std::process::Command;

#[test]
fn distribution_is_portable() {
    let output = Command::new(env!("CARGO"))
        .args([
            "tree",
            "--locked",
            "-p",
            "lifthrasir-distribution",
            "--target",
            "all",
            "--edges",
            "normal,build",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for name in String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter_map(|line| line.split_whitespace().next())
    {
        assert!(
            !name.starts_with("bevy_")
                && !matches!(
                    name,
                    "bevy" | "lifthrasir" | "net-aesir" | "net-contract" | "ro-formats"
                )
                && (!name.starts_with("lifthrasir-") || name == "lifthrasir-distribution"),
            "unexpected distribution dependency: {name}"
        );
    }
}
