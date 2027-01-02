//! User-defined clipboard detection rules and the rule-aware entry point.
//!
//! Custom rules run after the built-in detector. Built-in spans always win an
//! overlap; enabled custom rules are then applied in descending priority order
//! (stable for ties), so a higher-priority rule claims overlapping bytes before
//! a lower-priority rule fills the gaps. When the caller opts in, the
//! high-entropy heuristic runs next and fills only bytes that no built-in or
//! custom rule covered, so it is the lowest-priority content rule. Source-marker
//! coverage is added last, so a platform "confidential" marker still masks
//! every byte no rule found.
//!
//! Validation and matching share one compiler: keyword patterns are escaped
//! and optionally case-insensitive, regex patterns are used as written, and a
//! pattern that matches the empty string is rejected so a rule can never match
//! everywhere at zero width. Bad rules passed straight to
//! [`classify_with_rules`] are ignored instead of panicking; callers that
//! persist rules should run [`validate_custom_rules`] or
//! [`sanitize_custom_rules`] first.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fmt;

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::classify::{builtin_spans, finish_report};
use crate::entropy::high_entropy_candidates;
use crate::select::{Candidate, select};
use crate::types::{MaskStyle, SensitiveSpan, SensitivityKind, SensitivityReport};

/// Most custom rules accepted by validation or kept by sanitization.
pub const MAX_CUSTOM_RULES: usize = 64;
/// Longest accepted rule id, in Unicode characters.
pub const MAX_RULE_ID_CHARS: usize = 64;
/// Longest accepted rule display name, in Unicode characters.
pub const MAX_RULE_NAME_CHARS: usize = 48;
/// Longest accepted rule pattern, in Unicode characters.
pub const MAX_RULE_PATTERN_CHARS: usize = 256;
/// Most characters a `KeepEnds` mask may reveal on either end.
pub const MAX_MASK_KEEP: u8 = 8;
/// Lowest accepted rule priority.
pub const MIN_RULE_PRIORITY: i32 = -100;
/// Highest accepted rule priority.
pub const MAX_RULE_PRIORITY: i32 = 100;
/// Most non-empty matches one enabled rule may claim individually.
///
/// If a rule matches more often than this (for example, a pattern that matches
/// nearly every character), the rule switches to a fail-closed fallback: it
/// hides everything from the first over-cap match to the end of the text as a
/// single span. That bounds memory and work on large clipboards while never
/// leaving extra matches visible.
pub const MAX_RULE_MATCHES: usize = 4096;

/// Regex memory budget for one compiled rule pattern.
const RULE_REGEX_LIMIT: usize = 1 << 20;

/// How a custom rule's `pattern` is interpreted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleMatchMode {
    /// `pattern` is a regular expression used as written.
    #[default]
    Regex,
    /// `pattern` is a literal string; regex metacharacters are escaped.
    Keyword,
}

/// One user-defined detection rule.
///
/// `priority` orders custom rules against each other only: built-in spans
/// always take precedence over custom spans, whatever their priority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomRule {
    /// Local identifier, non-empty and unique within the rule list.
    #[serde(default)]
    pub id: String,
    /// Display name shown in settings; trimmed when sanitized.
    pub name: String,
    /// Regex or literal keyword, depending on `mode`.
    pub pattern: String,
    /// Whether `pattern` is a regex or a literal keyword.
    #[serde(default)]
    pub mode: RuleMatchMode,
    /// Keyword matching only; regex patterns keep their own inline flags.
    #[serde(default)]
    pub case_sensitive: bool,
    /// Kind reported for every match.
    pub kind: SensitivityKind,
    /// Mask style applied to every match.
    #[serde(default)]
    pub mask: MaskStyle,
    /// Disabled rules are kept in config but never matched.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Higher runs first; ties keep the input order.
    #[serde(default)]
    pub priority: i32,
}

fn default_enabled() -> bool {
    true
}

/// Why one rule in a list failed validation.
///
/// `index` is the 0-based position of the rule in the validated list, and the
/// [`fmt::Display`] form names it as `rule <index>: <message>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleError {
    /// 0-based position of the offending rule.
    pub index: usize,
    /// What was wrong with the rule.
    pub message: String,
}

impl fmt::Display for RuleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "rule {}: {}", self.index, self.message)
    }
}

impl std::error::Error for RuleError {}

fn rule_error(index: usize, message: impl Into<String>) -> RuleError {
    RuleError {
        index,
        message: message.into(),
    }
}

/// Validate a rule list that is about to be saved, imported, or applied.
///
/// Returns the first error with the 0-based rule position. Rules are checked
/// in field order; a duplicate id is reported before the duplicate rule's
/// other fields, so the id that collided is named. A list longer than
/// [`MAX_CUSTOM_RULES`] fails at index [`MAX_CUSTOM_RULES`], the first rule
/// that would be over the cap.
pub fn validate_custom_rules(rules: &[CustomRule]) -> Result<(), RuleError> {
    if rules.len() > MAX_CUSTOM_RULES {
        return Err(rule_error(
            MAX_CUSTOM_RULES,
            format!("at most {MAX_CUSTOM_RULES} custom rules are allowed"),
        ));
    }
    let mut seen = HashSet::with_capacity(rules.len());
    for (index, rule) in rules.iter().enumerate() {
        validate_rule_id(rule, index)?;
        if !seen.insert(rule.id.as_str()) {
            return Err(rule_error(index, format!("duplicate id \"{}\"", rule.id)));
        }
        validate_rule_without_id(rule, index)?;
        build_rule_regex(rule).map_err(|message| rule_error(index, message))?;
    }
    Ok(())
}

/// Trim rule names and drop rules that cannot be used.
///
/// Ids are not generated here: rules with an empty or duplicate id are
/// dropped, and the app layer prepares ids before saving. Any rule that fails
/// validation is dropped, the first [`MAX_CUSTOM_RULES`] surviving rules are
/// kept, and their order is preserved.
pub fn sanitize_custom_rules(rules: Vec<CustomRule>) -> Vec<CustomRule> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut sanitized = Vec::new();
    for mut rule in rules {
        if sanitized.len() >= MAX_CUSTOM_RULES {
            break;
        }
        rule.name = rule.name.trim().to_string();
        if rule.id.is_empty() || validate_single_rule(&rule, 0).is_err() {
            continue;
        }
        // Only a valid rule may claim an id: a rejected rule earlier in the
        // list must not make a later valid rule with the same id disappear.
        if !seen.insert(rule.id.clone()) {
            continue;
        }
        sanitized.push(rule);
    }
    sanitized
}

/// Classify text, optionally with user-defined rules and a source marker.
///
/// Built-in rules run first exactly as in [`crate::classify`], then enabled
/// custom rules in descending priority order (stable for ties), then
/// source-marker gaps when `source_marked` is true. Each custom candidate
/// carries its rule's kind and mask override; an overlapping built-in or
/// higher-priority span keeps its bytes and the lower-priority rule only fills
/// uncovered bytes. Disabled rules and rules that fail validation are ignored,
/// so a bad rule passed directly can never panic. This is
/// [`classify_with_options`] with `high_entropy` false: the high-entropy
/// heuristic is never enabled by this entry point.
pub fn classify_with_rules(
    text: &str,
    rules: &[CustomRule],
    source_marked: bool,
) -> SensitivityReport {
    classify_with_options(text, rules, source_marked, false)
}

/// Classify text with every option: custom rules, an optional source marker,
/// and the opt-in high-entropy heuristic.
///
/// The fixed order is:
///
/// 1. built-in rules (private key, JWT, API key, credential URL, IBAN,
///    national/regional IDs, bank card, OTP, secret assignment), exactly as in
///    [`crate::classify`];
/// 2. enabled, valid custom rules in descending priority order (stable for
///    ties), each carrying its kind and mask override;
/// 3. when `high_entropy` is true, high-entropy token candidates over bytes no
///    earlier rule covered;
/// 4. when `source_marked` is true, password gaps over every still-uncovered
///    byte.
///
/// A candidate from a later stage only fills bytes not already claimed, so
/// built-in and custom matches always win an overlap against the heuristic.
/// `high_entropy` defaults to off everywhere else in this crate: [`crate::classify`],
/// [`crate::classify_with_rules`], and [`crate::classify_with_source_mark`]
/// behave exactly as before. Disabled and invalid custom rules are ignored.
pub fn classify_with_options(
    text: &str,
    rules: &[CustomRule],
    source_marked: bool,
    high_entropy: bool,
) -> SensitivityReport {
    if text.is_empty() {
        return SensitivityReport::default();
    }
    let mut spans = builtin_spans(text);
    apply_custom_rules(text, rules, &mut spans);
    if high_entropy {
        select(high_entropy_candidates(text), &mut spans);
    }
    if source_marked {
        spans = add_source_mark_gaps(text, spans);
    }
    finish_report(spans)
}

/// Validate every field of one rule except pattern compilation, id uniqueness,
/// and the list-length cap.
fn validate_rule_fields(rule: &CustomRule, index: usize) -> Result<(), RuleError> {
    validate_rule_id(rule, index)?;
    validate_rule_without_id(rule, index)
}

/// Validate one rule in isolation (no uniqueness or list-length checks).
fn validate_single_rule(rule: &CustomRule, index: usize) -> Result<(), RuleError> {
    validate_rule_fields(rule, index)?;
    build_rule_regex(rule).map_err(|message| rule_error(index, message))?;
    Ok(())
}

fn validate_rule_id(rule: &CustomRule, index: usize) -> Result<(), RuleError> {
    if rule.id.is_empty() {
        return Err(rule_error(index, "id must not be empty"));
    }
    if rule.id.chars().count() > MAX_RULE_ID_CHARS {
        return Err(rule_error(
            index,
            format!("id must be at most {MAX_RULE_ID_CHARS} characters"),
        ));
    }
    if rule.id.chars().any(char::is_control) {
        return Err(rule_error(index, "id must not contain control characters"));
    }
    Ok(())
}

fn validate_rule_without_id(rule: &CustomRule, index: usize) -> Result<(), RuleError> {
    validate_rule_name(rule, index)?;
    validate_rule_pattern(rule, index)?;
    validate_rule_kind(rule, index)?;
    validate_rule_mask(rule, index)?;
    validate_rule_priority(rule, index)?;
    Ok(())
}

fn validate_rule_name(rule: &CustomRule, index: usize) -> Result<(), RuleError> {
    if rule.name.trim().is_empty() {
        return Err(rule_error(index, "name must not be empty"));
    }
    if rule.name.trim().chars().count() > MAX_RULE_NAME_CHARS {
        return Err(rule_error(
            index,
            format!("name must be at most {MAX_RULE_NAME_CHARS} characters"),
        ));
    }
    if rule.name.chars().any(char::is_control) {
        return Err(rule_error(
            index,
            "name must not contain control characters",
        ));
    }
    Ok(())
}

fn validate_rule_pattern(rule: &CustomRule, index: usize) -> Result<(), RuleError> {
    if rule.pattern.is_empty() {
        return Err(rule_error(index, "pattern must not be empty"));
    }
    if rule.pattern.chars().count() > MAX_RULE_PATTERN_CHARS {
        return Err(rule_error(
            index,
            format!("pattern must be at most {MAX_RULE_PATTERN_CHARS} characters"),
        ));
    }
    Ok(())
}

fn validate_rule_kind(rule: &CustomRule, index: usize) -> Result<(), RuleError> {
    if rule.kind == SensitivityKind::Unspecified {
        return Err(rule_error(index, "kind must not be unspecified"));
    }
    Ok(())
}

fn validate_rule_mask(rule: &CustomRule, index: usize) -> Result<(), RuleError> {
    if let MaskStyle::KeepEnds { head, tail } = rule.mask {
        if head > MAX_MASK_KEEP {
            return Err(rule_error(
                index,
                format!("mask head {head} exceeds maximum {MAX_MASK_KEEP}"),
            ));
        }
        if tail > MAX_MASK_KEEP {
            return Err(rule_error(
                index,
                format!("mask tail {tail} exceeds maximum {MAX_MASK_KEEP}"),
            ));
        }
        if u16::from(head) + u16::from(tail) == 0 {
            return Err(rule_error(index, "mask must reveal at least one character"));
        }
    }
    Ok(())
}

fn validate_rule_priority(rule: &CustomRule, index: usize) -> Result<(), RuleError> {
    if !(MIN_RULE_PRIORITY..=MAX_RULE_PRIORITY).contains(&rule.priority) {
        return Err(rule_error(
            index,
            format!(
                "priority {} is outside {}..={}",
                rule.priority, MIN_RULE_PRIORITY, MAX_RULE_PRIORITY
            ),
        ));
    }
    Ok(())
}

/// Compile one rule's pattern with the shared builder limits.
///
/// Keyword patterns are escaped, so every character is literal, and honour
/// `case_sensitive`; regex patterns are used as written and keep their own
/// inline flags (`case_sensitive` does not change them). Both forms reject a
/// pattern that can match empty or zero-width text anywhere: a zero-width
/// pattern such as `\b` would otherwise let `find_iter` return unbounded
/// matches without consuming input. Boundary assertions inside a non-empty
/// pattern (for example `^foo`) are allowed because every match still consumes
/// characters.
fn build_rule_regex(rule: &CustomRule) -> Result<Regex, String> {
    let pattern = match rule.mode {
        RuleMatchMode::Regex => rule.pattern.clone(),
        RuleMatchMode::Keyword => regex::escape(&rule.pattern),
    };
    let mut builder = RegexBuilder::new(&pattern);
    builder
        .size_limit(RULE_REGEX_LIMIT)
        .dfa_size_limit(RULE_REGEX_LIMIT);
    if rule.mode == RuleMatchMode::Keyword {
        builder.case_insensitive(!rule.case_sensitive);
    }
    let regex = builder
        .build()
        .map_err(|error| format!("invalid regex: {error}"))?;
    let hir = regex_syntax::Parser::new()
        .parse(&pattern)
        .map_err(|error| format!("invalid regex: {error}"))?;
    if hir.properties().minimum_len() == Some(0) {
        return Err("pattern must not be able to match empty or zero-width text".to_string());
    }
    Ok(regex)
}

/// Apply enabled, valid custom rules in descending priority order.
///
/// `sort_by` is stable, so rules with the same priority keep their input order.
fn apply_custom_rules(text: &str, rules: &[CustomRule], spans: &mut Vec<SensitiveSpan>) {
    // Direct API callers can bypass the command layer's list validation; only
    // the first MAX_CUSTOM_RULES valid, enabled rules in input order are
    // evaluated before priority sorting.
    let mut ordered: Vec<&CustomRule> = rules
        .iter()
        .filter(|rule| rule.enabled && validate_rule_fields(rule, 0).is_ok())
        .take(MAX_CUSTOM_RULES)
        .collect();
    ordered.sort_by_key(|rule| Reverse(rule.priority));
    for rule in ordered {
        let Ok(regex) = build_rule_regex(rule) else {
            continue;
        };
        let candidates = custom_candidates(text, &regex, rule);
        select(candidates, spans);
    }
}

/// Every non-overlapping, non-empty match of one rule, carrying the rule's kind
/// and mask override.
///
/// Zero-length matches (for example from `\b`, which does not match the empty
/// string but does match zero width inside text) are skipped, and a match that
/// somehow lands off a UTF-8 character boundary is ignored defensively. Once
/// [`MAX_RULE_MATCHES`] matches are collected, any further non-empty match
/// replaces the individual candidates with one hidden span covering the rest
/// of the text, so a dense rule cannot allocate unbounded spans or leave its
/// later matches unmasked.
fn custom_candidates(text: &str, regex: &Regex, rule: &CustomRule) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    for found in regex.find_iter(text) {
        if found.start() >= found.end()
            || !text.is_char_boundary(found.start())
            || !text.is_char_boundary(found.end())
        {
            continue;
        }
        if candidates.len() == MAX_RULE_MATCHES {
            candidates.push(Candidate::with_mask(
                found.start(),
                text.len(),
                rule.kind,
                MaskStyle::Hidden,
            ));
            return candidates;
        }
        candidates.push(Candidate::with_mask(
            found.start(),
            found.end(),
            rule.kind,
            match_mask(text, found.start(), found.end(), rule.mask),
        ));
    }
    candidates
}

/// Resolve the short-value decision for one match up front.
///
/// A keep-ends match whose character count is at most `head + tail` is hidden
/// completely. Recording that as `Hidden` before overlap resolution means a
/// later split cannot lose the decision and reveal head or tail characters from
/// a match that should have stayed hidden as a whole.
fn match_mask(text: &str, start: usize, end: usize, mask: MaskStyle) -> MaskStyle {
    match mask {
        MaskStyle::KeepEnds { head, tail }
            if text[start..end].chars().count() <= usize::from(head) + usize::from(tail) =>
        {
            MaskStyle::Hidden
        }
        other => other,
    }
}

/// Mask every byte not covered by a span as a Password gap for a source
/// marker. `spans` must be sorted and non-overlapping.
fn add_source_mark_gaps(text: &str, spans: Vec<SensitiveSpan>) -> Vec<SensitiveSpan> {
    let mut filled = Vec::with_capacity(spans.len() + 2);
    let mut cursor = 0usize;
    for span in spans {
        if span.start > cursor {
            filled.push(password_gap(cursor, span.start));
        }
        cursor = cursor.max(span.end);
        filled.push(span);
    }
    if cursor < text.len() {
        filled.push(password_gap(cursor, text.len()));
    }
    filled
}

fn password_gap(start: usize, end: usize) -> SensitiveSpan {
    SensitiveSpan {
        start,
        end,
        kind: SensitivityKind::Password,
        mask: None,
    }
}
