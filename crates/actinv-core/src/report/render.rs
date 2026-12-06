//! Rendering tables to fixed-width text, markdown and delimited formats.

use super::*;

// ---- fixed-width text ----

/// Renders a fixed-width text table.
pub fn render_table(table: &Table) -> String {
    let mut widths: Vec<usize> = table
        .headers
        .iter()
        .map(|header| header.chars().count())
        .collect();
    for row in &table.rows {
        for (column, cell) in row.iter().enumerate().take(widths.len()) {
            widths[column] = widths[column].max(cell.chars().count());
        }
    }
    let line = |cells: &[String]| -> String {
        let mut text = String::new();
        for (column, &width) in widths.iter().enumerate() {
            if column > 0 {
                text.push_str("  ");
            }
            let cell = cells.get(column).map(String::as_str).unwrap_or("");
            text.push_str(&format!("{cell:<width$}"));
        }
        text.trim_end().to_owned()
    };
    let mut out = String::new();
    if !table.title.is_empty() {
        out.push_str(&table.title);
        out.push('\n');
    }
    out.push_str(&line(&table.headers));
    out.push('\n');
    let rule: Vec<String> = widths.iter().map(|&width| "-".repeat(width)).collect();
    out.push_str(&line(&rule));
    for row in &table.rows {
        out.push('\n');
        out.push_str(&line(row));
    }
    out
}

// ---- rendering ----

pub(super) fn delimited_cell(cell: &str, format: Format) -> String {
    match format {
        Format::Csv if cell.contains([',', '"', '\n', '\r']) => {
            format!("\"{}\"", cell.replace('"', "\"\""))
        }
        Format::Tsv => cell.replace(['\t', '\n', '\r'], " "),
        _ => cell.to_owned(),
    }
}

fn delimited(table: &ReportTable, format: Format) -> String {
    let separator = if format == Format::Tsv { "\t" } else { "," };
    let line = |cells: Vec<String>| -> String {
        cells
            .iter()
            .map(|cell| delimited_cell(cell, format))
            .collect::<Vec<_>>()
            .join(separator)
    };
    let mut lines = vec![line(table.headers.clone())];
    for row in &table.rows {
        lines.push(line(row.iter().map(Cell::exact).collect()));
    }
    lines.join("\n")
}

fn markdown(table: &ReportTable) -> String {
    let escape = |cell: String| cell.replace('|', "\\|");
    let line = |cells: Vec<String>| -> String {
        format!(
            "| {} |",
            cells
                .into_iter()
                .map(escape)
                .collect::<Vec<_>>()
                .join(" | ")
        )
    };
    let mut out = format!("### {}\n\n", table.kind.title());
    out.push_str(&line(table.headers.clone()));
    out.push('\n');
    out.push_str(&line(
        table.headers.iter().map(|_| "---".to_owned()).collect(),
    ));
    for row in &table.rows {
        out.push('\n');
        out.push_str(&line(row.iter().map(Cell::human).collect()));
    }
    for note in &table.notes {
        out.push_str(&format!("\n\nNote: {note}"));
    }
    out
}

fn plain(table: &ReportTable) -> String {
    let mut out = render_table(&Table {
        title: table.kind.title().to_owned(),
        headers: table.headers.clone(),
        rows: table
            .rows
            .iter()
            .map(|row| row.iter().map(Cell::human).collect())
            .collect(),
    });
    for note in &table.notes {
        out.push_str(&format!("\nNote: {note}"));
    }
    out
}

/// Renders a built table in the given format.
pub fn render(table: &ReportTable, format: Format) -> String {
    match format {
        Format::Csv | Format::Tsv => delimited(table, format),
        Format::Markdown => markdown(table),
        Format::Text => plain(table),
    }
}

fn render_unavailable(kind: TableKind, reason: &str, format: Format) -> String {
    match format {
        Format::Markdown => format!("### {}\n\nUnavailable: {reason}", kind.title()),
        _ => format!("{}\n  unavailable: {reason}", kind.title()),
    }
}

/// The whole report as one stream. Delimited formats name each table in a `# name` line when
/// more than one is present, and omit unavailable tables (their reasons go to standard error).
pub fn render_stream(outcomes: &[Outcome], format: Format) -> String {
    let delimited_format = matches!(format, Format::Csv | Format::Tsv);
    let available = outcomes
        .iter()
        .filter(|outcome| outcome.built.is_ok())
        .count();
    let mut parts = Vec::new();
    for outcome in outcomes {
        match &outcome.built {
            Ok(table) if delimited_format && available > 1 => parts.push(format!(
                "# {}\n{}",
                outcome.kind.name(),
                render(table, format)
            )),
            Ok(table) => parts.push(render(table, format)),
            Err(reason) if !delimited_format => {
                parts.push(render_unavailable(outcome.kind, reason, format));
            }
            Err(_) => {}
        }
    }
    parts.join("\n\n")
}
