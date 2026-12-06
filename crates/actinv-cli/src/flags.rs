//! What every command's option parsing shares: `--name=value`, and the hint for a mistyped flag.

/// `--name=value` as `(name, value)`, split at the first `=`; `None` for any other argument.
pub(crate) fn split_assignment(arg: &str) -> Option<(&str, &str)> {
    if arg.starts_with("--") {
        arg.split_once('=')
    } else {
        None
    }
}

/// `args` with each `--name=value` of a `valued` option rewritten as `--name`, `value`, so a
/// parser written for `--name value` takes both. An argument that is itself the value of a
/// valued option is left alone; so is `--name=value` for any option not in `valued`.
pub(crate) fn expand_assignments(args: &[String], valued: &[&str]) -> Vec<String> {
    let mut expanded = Vec::with_capacity(args.len());
    let mut is_value = false;
    for arg in args {
        if is_value {
            is_value = false;
            expanded.push(arg.clone());
        } else if let Some((name, value)) =
            split_assignment(arg).filter(|(name, _)| valued.contains(name))
        {
            expanded.push(name.to_owned());
            expanded.push(value.to_owned());
        } else {
            is_value = valued.contains(&arg.as_str());
            expanded.push(arg.clone());
        }
    }
    expanded
}

/// `"; did you mean --x?"` when a flag of `known` is within two edits of `typed`, else nothing.
/// Whatever follows an `=` in `typed` is not part of the name.
pub(crate) fn did_you_mean(typed: &str, known: &[&str]) -> String {
    let typed = typed.split('=').next().unwrap_or(typed);
    known
        .iter()
        .map(|flag| (crate::help::edit_distance(typed, flag), *flag))
        .filter(|(distance, flag)| {
            *distance > 0 && *distance <= 2 && *distance < flag.trim_start_matches('-').len()
        })
        .min()
        .map(|(_, flag)| format!("; did you mean {flag}?"))
        .unwrap_or_default()
}

/// The message for a flag the command does not take: `unknown option --x`, then the hint.
pub(crate) fn unknown_option(typed: &str, known: &[&str]) -> String {
    format!("unknown option {typed}{}", did_you_mean(typed, known))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_assignment_splits_at_the_first_equals() {
        assert_eq!(split_assignment("--out=a=b"), Some(("--out", "a=b")));
        assert_eq!(split_assignment("--out="), Some(("--out", "")));
        assert_eq!(split_assignment("--out"), None);
        assert_eq!(split_assignment("a=b"), None);
    }

    #[test]
    fn expansion_rewrites_only_valued_assignments() {
        let args: Vec<String> = [
            "a.json",
            "--out=x",
            "--strict=1",
            "--step",
            "--n=2",
            "--n=3",
        ]
        .iter()
        .map(|arg| (*arg).to_owned())
        .collect();
        let expanded = expand_assignments(&args, &["--out", "--step", "--n"]);
        assert_eq!(
            expanded,
            [
                "a.json",
                "--out",
                "x",
                "--strict=1",
                "--step",
                "--n=2",
                "--n",
                "3"
            ]
        );
    }

    #[test]
    fn a_near_miss_is_suggested_and_a_far_one_is_not() {
        let known = ["--tables", "--format", "--out"];
        assert_eq!(did_you_mean("--tabel", &known), "; did you mean --tables?");
        assert_eq!(
            did_you_mean("--tabel=tab1", &known),
            "; did you mean --tables?"
        );
        assert_eq!(did_you_mean("--zzzzzz", &known), "");
        assert_eq!(did_you_mean("--tables", &known), "");
        assert_eq!(
            unknown_option("--frmat", &known),
            "unknown option --frmat; did you mean --format?"
        );
        assert_eq!(
            unknown_option("--zzzzzz", &known),
            "unknown option --zzzzzz"
        );
    }
}
