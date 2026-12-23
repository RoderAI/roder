use super::*;

#[test]
fn describes_common_reads_and_searches() {
    for (command, action, detail) in [
        (
            "rg -ni 'foo|bar' crates/tui -g '*.rs' | head -60",
            "Search",
            "“foo|bar” in crates/tui",
        ),
        (
            "sed -n '340,420p' crates/core/src/turn_driver.rs",
            "Read",
            "turn_driver.rs:340–420",
        ),
        (
            "head -n 20 'src/file with spaces.rs'",
            "Read",
            "file with spaces.rs",
        ),
        ("cat src/main.rs | sed -n '1,12p'", "Read", "main.rs:1–12"),
        ("rg --files crates/tui", "List files", "crates/tui"),
        ("rg -n -- '-test' ./src", "Search", "“-test” in ./src"),
        (
            "cat a.rs; sed -n '1,8p' b.rs; rg 'task' src | head -50",
            "Read & search",
            "a.rs, b.rs:1–8 +1 more",
        ),
        ("cat 'a; b.rs' &&\nhead -50 c.rs", "Read", "a; b.rs, c.rs"),
    ] {
        assert_eq!(summarize(command), summary(action, detail), "{command}");
    }
}

#[test]
fn does_not_label_scripts_with_other_effects_as_reads() {
    for command in [
        "cat one > two",
        "sed -i 's/foo/bar/' config",
        "sed -n '1w out.txt' input.txt",
        "rg --pre ./script 'task' src",
        "rg \"$(rm test)\" src",
        "rg `rm test` src",
        "cat <(rm test)",
        "cat <<EOF\n$(rm test)\nEOF",
        "T=$(rm test); cat readme",
        "(cat one; rm two) | head",
        "f() { rm two; }; f; cat one",
        "for f in a b; do cat $f; rm $f; done",
        "if [ -f a ]; then rm a; fi; cat b",
        "bash -c 'cat a; rm a'",
        "rg -l task src | xargs rm",
        "find . -name '*.tmp' -delete",
        "find . -exec rm {} +",
        "sed 's/a/id/e' input.txt",
        "sed 's/a/b/w out.txt' input.txt",
        "awk '{ print > \"out\" }' input.txt",
        "awk 'BEGIN { system(\"id\") }'",
        "sort -o input.txt input.txt",
        "git checkout main",
        "eval cat one",
        "$TOOL one",
        "cat readme | tee copy",
        "cat one; rm two",
        "cat one &&",
        "cat 'unterminated",
    ] {
        let action = summarize(command).action;
        assert!(
            action.starts_with("Run") || matches!(action, "Write" | "Edit"),
            "{command}: {action}"
        );
    }
    assert_eq!(
        summarize("cargo test -- --nocapture"),
        summary("Run", "cargo test")
    );
    assert_eq!(
        summarize("python3 -c 'print(1)'"),
        summary("Run", "python3")
    );
}

/// Shapes that agents, Claude in particular, send all the time.
#[test]
fn names_scripts_by_what_they_inspect() {
    for (command, action, detail) in [
        (
            "cd ~/w/roder && cat src/main.rs 2>/dev/null",
            "Read",
            "main.rs",
        ),
        (
            "cd crates; sed -n '1,40p' a.rs; echo ---; sed -n '5,9p;20p' b.rs",
            "Read",
            "a.rs:1–40, b.rs:5–9,20",
        ),
        ("sed -n '1,2p;4p;9,$p' a.rs", "Read", "a.rs:1–2…"),
        ("sed -n '9,$p' a.rs", "Read", "a.rs:9–end"),
        ("sed -n '/fn main/,/^}/p' a.rs | head -40", "Read", "a.rs"),
        ("cat a.rs | sed 's/x/y/g' | cut -c1-80", "Read", "a.rs"),
        ("cat -n a.rs | sed -n '3,7p'", "Read", "a.rs:3–7"),
        (
            "git -C ../x show origin/main:src/lib.rs | sed -n '1,9p'",
            "Read",
            "lib.rs:1–9",
        ),
        (
            "for f in one two; do echo \"== $f\"; head -5 docs/$f.md; done",
            "Read",
            "one.md, two.md",
        ),
        ("P=src/a.rs; cat \"$P\"", "Read", "a.rs"),
        (
            "for f in $(git ls-files); do cat $f; done",
            "Run commands",
            "git ls-files, read files",
        ),
        ("jq -r '.a | .b' < data.json", "Read", "data.json"),
        (
            "cd ~/w/roder; grep -rnE 'a|b' --include='*.rs' -A3 | head",
            "Search",
            "“a|b” in roder",
        ),
        (
            "rg -n task src 2>&1 | grep -v test | sort | uniq -c",
            "Search",
            "“task” in src",
        ),
        (
            "rg -l task src | xargs sed -n '1,5p'",
            "Search",
            "“task” in src",
        ),
        (
            "find . -name '*.rs' -not -path './target/*'",
            "List files",
            ".",
        ),
        (
            "ls -la src # the sources\nwc -l src/*.rs",
            "List files",
            "src, src/*.rs",
        ),
    ] {
        assert_eq!(summarize(command), summary(action, detail), "{command}");
    }
}

#[test]
fn leads_with_what_a_script_runs_or_changes() {
    for (command, action, detail) in [
        (
            "cd app && cargo test -p x 2>&1 | tail -5",
            "Run",
            "cargo test",
        ),
        (
            "export A=1; FOO=bar timeout 60 cargo +nightly build > /tmp/log",
            "Run",
            "cargo build",
        ),
        ("mise exec -- cargo fmt --all", "Run", "cargo fmt"),
        ("sleep 5 && echo done", "Run", "sleep"),
        ("cd app", "Run", "cd"),
        ("gh pr view 12 --json state", "Run", "gh pr view"),
        (
            "python3 scripts/check.py --token secret",
            "Run",
            "python3 check.py",
        ),
        ("python3 - <<'EOF'\nprint('$(x)')\nEOF", "Run", "python3"),
        (
            "cat a.rs; git status --short; git -C ../x log -3; rg task src",
            "Run commands",
            "git status, git log, read a.rs +1 more",
        ),
        ("cat > src/a.py <<'EOF'\nrm -rf /\nEOF", "Write", "a.py"),
        ("cat one > two", "Write", "two"),
        ("echo hi | tee notes.md", "Write", "notes.md"),
        ("sed -i '' 's/a/b/' src/a.rs src/b.rs", "Edit", "a.rs, b.rs"),
        (
            "sed -i 's/a/b/' a.rs && cargo check",
            "Run commands",
            "edit a.rs, cargo check",
        ),
        ("case $x in a) rm b;; esac", "Run", "shell command"),
        ("cat a.rs )", "Run", "shell command"),
    ] {
        assert_eq!(summarize(command), summary(action, detail), "{command}");
    }
}

#[test]
fn display_lines_keep_every_character_of_the_command() {
    let command = "for f in a b; do cat \"$(ls; pwd)\" 2>&1 | head; done; (x; y) && z";
    let lines = command_display_lines(command);
    assert!(lines.len() > 3, "{lines:?}");
    assert_eq!(
        lines.concat().replace(' ', ""),
        command.replace(' ', ""),
        "{lines:?}"
    );
}
