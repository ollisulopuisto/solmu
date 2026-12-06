//! The systemd unit for the Send Later scheduler may only set variables the
//! binary reads. A name the binary ignores works only while the default
//! happens to match.

use std::fs;

fn read(path: &str) -> String {
    fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_else(|error| panic!("cannot read {path}: {error}"))
}

/// Every `Environment=NAME=value` name in the unit that belongs to this app.
fn unit_variables(unit: &str) -> Vec<String> {
    unit.lines()
        .filter_map(|line| line.trim().strip_prefix("Environment="))
        .filter_map(|rest| rest.split('=').next())
        .filter(|name| {
            ["SOLMU_", "ZAPFAST_", "BEEPER_"]
                .iter()
                .any(|prefix| name.starts_with(prefix))
        })
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_scheduler_unit_only_sets_variables_the_binary_reads() {
    let unit = read("contrib/send-later/zapfast-scheduler.service");
    let binary = read("src/bin/solmu-scheduler.rs");
    let names = unit_variables(&unit);
    // Positive control: the check really sees the unit's variables, including
    // one the binary does read.
    assert!(
        names.iter().any(|name| name == "SOLMU_LISTEN"),
        "the parser found no SOLMU_LISTEN in the unit: {names:?}"
    );
    assert!(
        binary.contains("\"SOLMU_LISTEN\""),
        "the binary no longer reads SOLMU_LISTEN, so this check proves nothing"
    );
    let ignored: Vec<&String> = names
        .iter()
        .filter(|name| !binary.contains(&format!("\"{name}\"")))
        .collect();
    assert!(
        ignored.is_empty(),
        "the unit sets variables the binary never reads: {ignored:?}"
    );
}
