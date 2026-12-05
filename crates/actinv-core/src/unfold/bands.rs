//! Report bands and response windows on the group structure.

/// Each requested edge snapped to the nearest group boundary in ln E; duplicates collapse.
pub fn snap_bands(bounds: &[f64], edges: &[f64]) -> Result<Vec<(f64, usize)>, String> {
    let mut snapped: Vec<(f64, usize)> = Vec::new();
    for &edge in edges {
        if !edge.is_finite() || edge <= 0.0 {
            return Err(format!("unfold: report band edge {edge} must be positive"));
        }
        let mut best = 0usize;
        let mut best_distance = f64::INFINITY;
        for (k, &b) in bounds.iter().enumerate() {
            if b <= 0.0 {
                continue;
            }
            let distance = (b.ln() - edge.ln()).abs();
            if distance < best_distance {
                best_distance = distance;
                best = k;
            }
        }
        if let Some(&(_, last)) = snapped.last() {
            if best < last {
                return Err("unfold: report_bands_eV must ascend".into());
            }
            if best == last {
                continue;
            }
        }
        snapped.push((edge, best));
    }
    if snapped.len() < 2 {
        return Err("unfold: report_bands_eV must span at least one group".into());
    }
    Ok(snapped)
}

/// Index of the first entry where the ascending cumulative share of `weights` reaches `level`.
pub fn window_index(weights: &[f64], level: f64) -> Option<usize> {
    let total: f64 = weights.iter().sum();
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    let mut cumulative = 0.0;
    for (k, w) in weights.iter().enumerate() {
        cumulative += w;
        if cumulative >= level * total {
            return Some(k);
        }
    }
    Some(weights.len() - 1)
}
