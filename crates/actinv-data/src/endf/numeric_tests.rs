//! Structural checks of the fixed-width record readers and the tape sectioner.

use super::*;

/// One 80-column record: six 11-character fields, then MAT, MF, MT and a sequence number.
fn line(fields: [&str; 6], mat: i32, mf: i32, mt: i32) -> String {
    let data: String = fields
        .into_iter()
        .map(|value| format!("{value:>11}"))
        .collect();
    format!("{data}{mat:>4}{mf:>2}{mt:>3}{:>5}", 1)
}

fn blank(mat: i32, mf: i32, mt: i32) -> String {
    line([""; 6], mat, mf, mt)
}

/// Payload records holding `values` six to a line.
fn packed(values: &[String]) -> Vec<String> {
    values
        .chunks(6)
        .map(|chunk| {
            let mut fields = [""; 6];
            for (slot, value) in fields.iter_mut().zip(chunk) {
                *slot = value.as_str();
            }
            line(fields, 1, 3, 102)
        })
        .collect()
}

/// A TAB1 (`points` present) or TAB2 (`points` empty) record whose header declares `np` points.
fn table_lines(np: usize, interpolation: &[(i64, i64)], points: &[(f64, f64)]) -> Vec<String> {
    let n1 = interpolation.len().to_string();
    let n2 = np.to_string();
    let mut lines = vec![line(["0", "0", "0", "0", &n1, &n2], 1, 3, 102)];
    let ranges: Vec<String> = interpolation
        .iter()
        .flat_map(|&(nbt, law)| [nbt.to_string(), law.to_string()])
        .collect();
    lines.extend(packed(&ranges));
    let values: Vec<String> = points
        .iter()
        .flat_map(|&(x, y)| [x.to_string(), y.to_string()])
        .collect();
    lines.extend(packed(&values));
    lines
}

fn borrowed(lines: &[String]) -> Vec<&str> {
    lines.iter().map(String::as_str).collect()
}

#[test]
fn tab1_reader_returns_ranges_points_and_the_next_index() {
    let points = [(1.0, 10.0), (2.0, 20.0), (2.0, 30.0), (4.0, 40.0)];
    let mut lines = table_lines(4, &[(2, 2), (4, 5)], &points);
    lines.push(blank(1, 3, 0));
    let refs = borrowed(&lines);
    let (record, next) = read_tab1_checked(&refs, 0).unwrap();
    assert_eq!(next, lines.len() - 1);
    assert_eq!(record.head.n1, 2);
    assert_eq!(record.head.n2, 4);
    assert_eq!(record.interpolation, vec![(2, 2), (4, 5)]);
    assert_eq!(record.points, points.to_vec());
    // Reading from a later index starts at that record.
    let mut shifted = vec![blank(1, 3, 0)];
    shifted.extend(lines.iter().cloned());
    let refs = borrowed(&shifted);
    let (again, next) = read_tab1_checked(&refs, 1).unwrap();
    assert_eq!(again, record);
    assert_eq!(next, shifted.len() - 1);
    // A table without points is legal when it declares none.
    let (empty, _) = read_tab1_checked(&borrowed(&table_lines(0, &[], &[])), 0).unwrap();
    assert!(empty.points.is_empty() && empty.interpolation.is_empty());
}

#[test]
fn tab1_reader_rejects_inconsistent_interpolation_and_ordering() {
    let points = [(1.0, 1.0), (2.0, 2.0), (3.0, 3.0), (4.0, 4.0)];
    let read = |np: usize, ranges: &[(i64, i64)], points: &[(f64, f64)]| {
        read_tab1_checked(&borrowed(&table_lines(np, ranges, points)), 0)
    };
    assert!(read(4, &[(4, 2)], &points).is_ok());
    assert!(read(4, &[(1, 1), (4, 2)], &points).is_ok());
    // NBT beyond NP, short of NP, not increasing, zero or negative.
    assert!(read(4, &[(5, 2)], &points).is_err());
    assert!(read(4, &[(3, 2)], &points).is_err());
    assert!(read(4, &[(3, 2), (3, 2), (4, 2)], &points).is_err());
    assert!(read(4, &[(3, 2), (2, 2), (4, 2)], &points).is_err());
    assert!(read(4, &[(0, 2), (4, 2)], &points).is_err());
    assert!(read(4, &[(-2, 2), (4, 2)], &points).is_err());
    // Only the five one-dimensional laws are accepted for a TAB1.
    for law in [0, 6, 11, 21] {
        assert!(read(4, &[(4, law)], &points).is_err(), "INT={law}");
    }
    for law in 1..=5 {
        assert!(read(4, &[(4, law)], &points).is_ok(), "INT={law}");
    }
    // Points declared but no ranges, and abscissae that decrease.
    assert!(read(4, &[], &points).is_err());
    let decreasing = [(1.0, 1.0), (3.0, 2.0), (2.0, 3.0), (4.0, 4.0)];
    assert!(read(4, &[(4, 2)], &decreasing).is_err());
    // Fewer point records than declared.
    assert!(read(5, &[(5, 2)], &points).is_err());
}

#[test]
fn tab2_reader_accepts_the_declared_interpolation_families_only() {
    let read = |np: usize, ranges: &[(i64, i64)]| {
        read_tab2_checked(&borrowed(&table_lines(np, ranges, &[])), 0)
    };
    let (record, next) = read(6, &[(2, 1), (6, 22)]).unwrap();
    assert_eq!(record.interpolation, vec![(2, 1), (6, 22)]);
    assert_eq!(record.head.n2, 6);
    assert_eq!(next, 2);
    for law in (1..=5).chain(11..=15).chain(21..=25) {
        assert!(read(3, &[(3, law)]).is_ok(), "INT={law}");
    }
    for law in [0, 6, 10, 16, 20, 26, 30] {
        assert!(read(3, &[(3, law)]).is_err(), "INT={law}");
    }
    assert!(read(3, &[(4, 2)]).is_err());
    assert!(read(3, &[(2, 2)]).is_err());
    assert!(read(3, &[(2, 2), (2, 2), (3, 2)]).is_err());
    assert!(read(3, &[(0, 2), (3, 2)]).is_err());
    assert!(read(3, &[]).is_err());
    assert!(read(0, &[]).is_ok());
}

#[test]
fn control_fields_are_read_from_exactly_the_documented_columns() {
    let record = line(["a", "b", "c", "d", "e", "f"], 125, 3, 102);
    assert_eq!(record.len(), 80);
    assert_eq!(tail(&record), Some((125, 3, 102)));
    assert_eq!(checked_tail(&record).unwrap(), (125, 3, 102));
    // The tail needs columns up to 75 and no sequence number.
    assert_eq!(tail(&record[..75]), Some((125, 3, 102)));
    assert_eq!(checked_tail(&record[..75]).unwrap(), (125, 3, 102));
    assert_eq!(tail(&record[..74]), None);
    assert!(checked_tail(&record[..74]).is_err());
    // TEND-style negative MAT, blank MF/MT.
    let tend = line([""; 6], -1, 0, 0);
    assert_eq!(tail(&tend), Some((-1, 0, 0)));
    assert_eq!(checked_tail(&tend).unwrap(), (-1, 0, 0));
    let explicit_plus = format!("{:66}{:>4}{:>2}{:>3}", "", "+7", 1, 2);
    assert_eq!(tail(&explicit_plus), Some((7, 1, 2)));
    // Garbage in a control column.
    let garbage = format!("{:66}{:>4}{:>2}{:>3}", "", "ab", 3, 4);
    assert_eq!(tail(&garbage), None);
    assert!(checked_tail(&garbage).is_err());
    let lone_sign = format!("{:66}{:>4}{:>2}{:>3}", "", "-", 3, 4);
    assert_eq!(tail(&lone_sign), None);

    let data = "abcdefghijklmno";
    let split = fields(data);
    assert_eq!(split[0], "abcdefghijk");
    assert_eq!(split[1], "lmno");
    assert!(split[2..].iter().all(|field| field.is_empty()));
    assert_eq!(fields("abcdefghijk")[0], "abcdefghijk");
    assert_eq!(fields("abcdefghijk")[1], "");
    assert_eq!(fields("abcdefghijkl")[1], "l");
    assert_eq!(fields("")[0], "");

    assert!(checked_fields(&record).is_ok());
    assert_eq!(checked_fields(&record).unwrap()[5].len(), 11);
    assert!(checked_fields(&record[..66]).is_ok());
    assert!(checked_fields(&record[..65]).is_err());
}

#[test]
fn tapes_split_into_sections_at_each_send() {
    let tape = [
        blank(1, 1, 451),
        blank(1, 1, 451),
        blank(1, 1, 0),
        blank(1, 0, 0),
        blank(1, 3, 102),
        blank(1, 3, 102),
        blank(1, 3, 102),
        blank(1, 3, 0),
        blank(1, 0, 0),
        blank(0, 0, 0),
        blank(-1, 0, 0),
    ];
    for separator in ["\n", "\r\n"] {
        let text = format!("{}{separator}{separator}{separator}", tape.join(separator));
        let sections = parse_sections(&text).unwrap();
        let shape: Vec<_> = sections
            .iter()
            .map(|s| (s.mat, s.mf, s.mt, s.lines.len()))
            .collect();
        assert_eq!(shape, vec![(1, 1, 451, 2), (1, 3, 102, 3)]);
        assert!(sections[1]
            .lines
            .iter()
            .all(|l| tail(l) == Some((1, 3, 102))));
    }
    // Control records outside a section never start one.
    let stray = [
        blank(1, 1, 0),
        blank(1, 0, 5),
        blank(0, 3, 5),
        blank(2, 3, 0),
    ];
    assert!(parse_sections(&stray.join("\n")).unwrap().is_empty());
    assert!(parse_sections("").unwrap().is_empty());
}

#[test]
fn malformed_tapes_are_rejected() {
    let section = |mat, mf, mt| [blank(mat, mf, mt), blank(mat, mf, mt)];
    let join = |records: &[String]| records.join("\n");
    let good = [
        section(1, 3, 102).to_vec(),
        vec![blank(1, 3, 0), blank(1, 0, 0)],
    ]
    .concat();
    assert!(parse_sections(&join(&good)).is_ok());
    // No SEND before end of tape, before the next section, or before FEND.
    assert!(parse_sections(&join(&section(1, 3, 102))).is_err());
    let mut unsent = section(1, 3, 102).to_vec();
    unsent.extend(section(1, 3, 16));
    assert!(parse_sections(&join(&unsent)).is_err());
    let mut fend = section(1, 3, 102).to_vec();
    fend.push(blank(1, 0, 0));
    assert!(parse_sections(&join(&fend)).is_err());
    // A SEND must carry the section's own MAT and MF.
    for (mat, mf) in [(2, 3), (1, 6)] {
        let mut wrong = section(1, 3, 102).to_vec();
        wrong.push(blank(mat, mf, 0));
        assert!(parse_sections(&join(&wrong)).is_err(), "MAT={mat} MF={mf}");
    }
    // A section may not appear twice.
    let mut twice = good.clone();
    twice.extend(good.iter().cloned());
    assert!(parse_sections(&join(&twice)).is_err());
    // Blank records inside the tape, and truncated or non-ASCII records.
    let mut interior = good.clone();
    interior.insert(1, String::new());
    assert!(parse_sections(&join(&interior)).is_err());
    assert!(parse_sections("short record").is_err());
    assert!(parse_sections(&join(&[blank(1, 3, 102).replace('1', "é")])).is_err());
}
