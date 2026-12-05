//! Text helpers shared by the MCNP `meshtal` and `mctal` readers.

pub(super) fn require_source_rate(source_rate: f64) -> Result<(), String> {
    if !source_rate.is_finite() || source_rate <= 0.0 {
        return Err("source rate must be finite and positive, in source s^-1".into());
    }
    Ok(())
}

pub(super) fn parse_mcnp_float(token: &str, context: &str) -> Result<f64, String> {
    let normalized = token.replace(['D', 'd'], "E");
    let value = normalized.parse::<f64>().or_else(|original_error| {
        let bytes = normalized.as_bytes();
        let exponent = (1..bytes.len()).rev().find(|&index| {
            matches!(bytes[index], b'+' | b'-')
                && bytes[index - 1].is_ascii_digit()
                && !matches!(bytes[index - 1], b'E' | b'e')
        });
        let Some(index) = exponent else {
            return Err(original_error);
        };
        let mut repaired = normalized.clone();
        repaired.insert(index, 'E');
        repaired.parse::<f64>()
    });
    let value = value.map_err(|_| format!("invalid MCNP {context} value '{token}'"))?;
    if !value.is_finite() {
        return Err(format!("nonfinite MCNP {context} value '{token}'"));
    }
    Ok(value)
}

pub(super) fn parse_values_after_colon(line: &str, context: &str) -> Result<Vec<f64>, String> {
    let (_, values) = line
        .split_once(':')
        .ok_or_else(|| format!("MCNP {context} line has no colon"))?;
    let parsed: Vec<f64> = values
        .split_whitespace()
        .map(|token| parse_mcnp_float(token, context))
        .collect::<Result<_, _>>()?;
    if parsed.len() < 2 {
        return Err(format!("MCNP {context} has fewer than two boundaries"));
    }
    Ok(parsed)
}

pub(super) fn validate_spatial_boundaries(boundaries: &[f64], axis: &str) -> Result<(), String> {
    if boundaries.len() < 2
        || boundaries.iter().any(|value| !value.is_finite())
        || boundaries.windows(2).any(|pair| pair[1] <= pair[0])
    {
        return Err(format!(
            "MCNP {axis} boundaries must be finite and strictly increasing"
        ));
    }
    Ok(())
}

pub(super) fn selected_mcnp_block<'a>(
    lines: &'a [&'a str],
    prefix: &str,
    tally_id: u64,
) -> Result<&'a [&'a str], String> {
    let starts: Vec<(usize, u64)> = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            let trimmed = line.trim_start();
            let remainder = trimmed.strip_prefix(prefix)?;
            let id = remainder.split_whitespace().next()?.parse().ok()?;
            Some((index, id))
        })
        .collect();
    let selected = starts
        .iter()
        .position(|(_, id)| *id == tally_id)
        .ok_or_else(|| format!("MCNP tally {tally_id} was not found"))?;
    let begin = starts[selected].0;
    let end = starts
        .get(selected + 1)
        .map_or(lines.len(), |(index, _)| *index);
    Ok(&lines[begin..end])
}
