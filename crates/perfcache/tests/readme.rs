//! The README's Rust examples must be the files in `examples/`, which `./check` compiles.

fn rust_blocks(readme: &str) -> Vec<&str> {
    readme
        .split("```rust\n")
        .skip(1)
        .filter_map(|rest| rest.split("```").next())
        .collect()
}

#[test]
fn readme_examples_match_the_example_programs() {
    let blocks = rust_blocks(include_str!("../../../README.md"));
    assert_eq!(blocks.len(), 2, "README has the L1 and two-tier examples");
    assert_eq!(
        blocks[0],
        include_str!("../examples/l1.rs"),
        "update the README to match examples/l1.rs"
    );
    assert_eq!(
        blocks[1],
        include_str!("../examples/two_tier.rs"),
        "update the README to match examples/two_tier.rs"
    );
}
