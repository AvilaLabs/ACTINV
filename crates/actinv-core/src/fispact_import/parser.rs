//! The deck parser: tokens into commands, with PULSE loops as a tree.

use super::*;

/// The section of the deck (manual section 4): library preparation up to FISPACT, initial
/// conditions up to the first TIME, then the inventory calculation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Library,
    Initial,
    Inventory,
}

impl Phase {
    pub(super) fn name(self) -> &'static str {
        match self {
            Phase::Library => "library",
            Phase::Initial => "initial",
            Phase::Inventory => "inventory",
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Command {
    /// canonical keyword name; the upper-cased word itself when `known` is false; `*` for a
    /// text line outside FISPACT/END
    pub(super) keyword: String,
    pub(super) known: bool,
    pub(super) line: usize,
    pub(super) phase: Phase,
    /// raw argument words (for TIME the unit is already canonical)
    pub(super) args: Vec<String>,
}

#[derive(Debug, Clone)]
pub(super) enum Node {
    Cmd(Command),
    Pulse {
        cmd: Command,
        count: u64,
        body: Vec<Node>,
    },
}

pub(super) struct Parser<'a> {
    pub(super) tokens: &'a [Tok],
    pub(super) pos: usize,
    pub(super) phase: Phase,
    pub(super) ended: bool,
}

impl<'a> Parser<'a> {
    pub(super) fn peek_word(&self) -> Option<&'a Tok> {
        self.tokens.get(self.pos).filter(|token| !token.star)
    }

    pub(super) fn take_numbers(&mut self, limit: usize) -> Vec<String> {
        let mut out = Vec::new();
        while out.len() < limit {
            match self.peek_word() {
                Some(token) if parse_number(&token.text).is_some() => {
                    out.push(token.text.clone());
                    self.pos += 1;
                }
                _ => break,
            }
        }
        out
    }

    /// Every word up to the next keyword. For the keywords whose arguments are numbers, nuclides,
    /// elements and a few sub-keywords (`nuclide_args`), a plain word that is none of these also
    /// ends the list: it is a keyword this importer does not know, and gets its own entry.
    pub(super) fn take_words(&mut self, nuclide_args: bool) -> Vec<String> {
        let mut out = Vec::new();
        while let Some(token) = self.peek_word() {
            if resolve_keyword(&token.text).is_some()
                || (nuclide_args && looks_like_unknown_keyword(&token.text))
            {
                break;
            }
            out.push(token.text.clone());
            self.pos += 1;
        }
        out
    }

    /// Exactly `count` further words (the body of a counted list).
    pub(super) fn take_exact(
        &mut self,
        count: usize,
        keyword: &str,
        line: usize,
    ) -> Result<Vec<String>, String> {
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            let token = self.peek_word().ok_or_else(|| {
                format!("line {line}: {keyword} lists fewer entries than its count declares")
            })?;
            out.push(token.text.clone());
            self.pos += 1;
        }
        Ok(out)
    }

    pub(super) fn command(
        &self,
        keyword: &str,
        known: bool,
        line: usize,
        args: Vec<String>,
    ) -> Command {
        Command {
            keyword: keyword.to_string(),
            known,
            line,
            phase: self.phase,
            args,
        }
    }

    /// Parse until END, the end of input, or (at depth > 0) the ENDPULSE closing the loop.
    /// The flag is true when the block was closed by ENDPULSE.
    pub(super) fn parse_nodes(&mut self, depth: usize) -> Result<(Vec<Node>, bool), String> {
        let mut nodes = Vec::new();
        while self.pos < self.tokens.len() && !self.ended {
            let token = self.tokens[self.pos].clone();
            self.pos += 1;
            if token.star {
                nodes.push(Node::Cmd(self.command(
                    "*",
                    true,
                    token.line,
                    vec![token.text],
                )));
                continue;
            }
            let Some((name, arity)) = resolve_keyword(&token.text) else {
                let args = self.take_numbers(usize::MAX);
                nodes.push(Node::Cmd(self.command(
                    &token.text.to_ascii_uppercase(),
                    false,
                    token.line,
                    args,
                )));
                continue;
            };
            match name {
                "ENDPULSE" => {
                    if depth == 0 {
                        return Err(format!(
                            "line {}: ENDPULSE without a matching PULSE",
                            token.line
                        ));
                    }
                    return Ok((nodes, true));
                }
                "PULSE" => {
                    if depth >= MAX_PULSE_DEPTH {
                        return Err(format!(
                            "line {}: PULSE loops nest deeper than {MAX_PULSE_DEPTH} levels",
                            token.line
                        ));
                    }
                    let args = self.take_numbers(1);
                    let count = args
                        .first()
                        .and_then(|raw| parse_number(raw))
                        .filter(|value| *value >= 0.0 && value.fract() == 0.0 && *value <= 1.0e9)
                        .ok_or_else(|| {
                            format!(
                                "line {}: PULSE needs a whole-number repeat count",
                                token.line
                            )
                        })? as u64;
                    let cmd = self.command(name, true, token.line, args);
                    let (body, closed) = self.parse_nodes(depth + 1)?;
                    if !closed {
                        return Err(format!(
                            "line {}: PULSE is not closed by ENDPULSE before the deck ends",
                            token.line
                        ));
                    }
                    nodes.push(Node::Pulse { cmd, count, body });
                }
                "END" => {
                    // an END title line follows; the rest of the file is ignored
                    let mut args = Vec::new();
                    if let Some(title) = self.tokens.get(self.pos).filter(|next| next.star) {
                        args.push(title.text.clone());
                        self.pos += 1;
                    }
                    nodes.push(Node::Cmd(self.command(name, true, token.line, args)));
                    self.ended = true;
                }
                "FISPACT" => {
                    let mut args = Vec::new();
                    if let Some(title) = self.tokens.get(self.pos).filter(|next| next.star) {
                        args.push(title.text.clone());
                        self.pos += 1;
                    }
                    nodes.push(Node::Cmd(self.command(name, true, token.line, args)));
                    self.phase = Phase::Initial;
                }
                "TIME" => {
                    let mut args = self.take_numbers(1);
                    if args.is_empty() {
                        return Err(format!("line {}: TIME needs a duration", token.line));
                    }
                    if let Some(unit) = self.peek_word().and_then(|next| time_unit(&next.text)) {
                        args.push(unit.to_string());
                        self.pos += 1;
                    }
                    nodes.push(Node::Cmd(self.command(name, true, token.line, args)));
                    self.phase = Phase::Inventory;
                }
                "MASS" | "FUEL" => {
                    let mut args = self.take_numbers(if name == "MASS" { 2 } else { 1 });
                    let want = if name == "MASS" { 2 } else { 1 };
                    if args.len() != want {
                        return Err(format!(
                            "line {}: {name} needs {}",
                            token.line,
                            if name == "MASS" {
                                "a total mass and an element count"
                            } else {
                                "a nuclide count"
                            }
                        ));
                    }
                    let count = parse_number(&args[want - 1])
                        .filter(|value| *value >= 1.0 && value.fract() == 0.0 && *value <= 10_000.0)
                        .ok_or_else(|| {
                            format!(
                                "line {}: {name} count must be a positive whole number",
                                token.line
                            )
                        })? as usize;
                    args.extend(self.take_exact(2 * count, name, token.line)?);
                    nodes.push(Node::Cmd(self.command(name, true, token.line, args)));
                }
                _ => {
                    let args = match arity {
                        Arity::Zero | Arity::Special => Vec::new(),
                        Arity::Numbers => self.take_numbers(usize::MAX),
                        Arity::Words => self.take_words(matches!(
                            name,
                            "OVER" | "PATH" | "ROUTES" | "POWER" | "PARTITION" | "BREMSSTRAHLUNG"
                        )),
                    };
                    nodes.push(Node::Cmd(self.command(name, true, token.line, args)));
                }
            }
        }
        Ok((nodes, false))
    }
}
