//! The README's L1 example must be `examples/l1.rs`, which `./check` compiles.

#[test]
fn readme_example_matches_the_example_program() {
    let readme = include_str!("../../../README.md");
    let example = include_str!("../examples/l1.rs");
    let block = readme
        .split("```rust\n")
        .nth(1)
        .and_then(|rest| rest.split("```").next())
        .expect("README has a rust code block");
    assert_eq!(block, example, "update the README to match examples/l1.rs");
}
