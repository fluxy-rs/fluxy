//! Known API-key prefixes: one table drives both the detection thresholds
//! and the prefix that the mask renderer is allowed to show.

/// How much token material must follow a known prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ApiKeyRule {
    /// At least this many characters from `[A-Za-z0-9_-]`.
    AtLeast(usize),
    /// Exactly this many ASCII alphanumeric characters, nothing else.
    ExactAlnum(usize),
}

/// One known key prefix and its minimum length rule.
pub(crate) struct ApiKeyPrefix {
    pub(crate) prefix: &'static str,
    pub(crate) rule: ApiKeyRule,
}

/// Known prefixes, longest first.
///
/// The order is significant: `sk-proj-` and `sk_live_` must be tried before
/// the generic `sk-`, both when validating a match and when [`find`] picks
/// the prefix a mask may reveal.
pub(crate) const PREFIXES: &[ApiKeyPrefix] = &[
    ApiKeyPrefix {
        prefix: "github_pat_",
        rule: ApiKeyRule::AtLeast(20),
    },
    ApiKeyPrefix {
        prefix: "sk_live_",
        rule: ApiKeyRule::AtLeast(16),
    },
    ApiKeyPrefix {
        prefix: "sk_test_",
        rule: ApiKeyRule::AtLeast(16),
    },
    ApiKeyPrefix {
        prefix: "rk_live_",
        rule: ApiKeyRule::AtLeast(16),
    },
    ApiKeyPrefix {
        prefix: "sk-proj-",
        rule: ApiKeyRule::AtLeast(16),
    },
    ApiKeyPrefix {
        prefix: "sk-ant-",
        rule: ApiKeyRule::AtLeast(16),
    },
    ApiKeyPrefix {
        prefix: "glpat-",
        rule: ApiKeyRule::AtLeast(16),
    },
    ApiKeyPrefix {
        prefix: "xoxb-",
        rule: ApiKeyRule::AtLeast(10),
    },
    ApiKeyPrefix {
        prefix: "xoxp-",
        rule: ApiKeyRule::AtLeast(10),
    },
    ApiKeyPrefix {
        prefix: "xoxa-",
        rule: ApiKeyRule::AtLeast(10),
    },
    ApiKeyPrefix {
        prefix: "xoxr-",
        rule: ApiKeyRule::AtLeast(10),
    },
    ApiKeyPrefix {
        prefix: "xoxs-",
        rule: ApiKeyRule::AtLeast(10),
    },
    ApiKeyPrefix {
        prefix: "ya29.",
        rule: ApiKeyRule::AtLeast(20),
    },
    ApiKeyPrefix {
        prefix: "pypi-",
        rule: ApiKeyRule::AtLeast(20),
    },
    ApiKeyPrefix {
        prefix: "AIza",
        rule: ApiKeyRule::AtLeast(30),
    },
    ApiKeyPrefix {
        prefix: "npm_",
        rule: ApiKeyRule::AtLeast(20),
    },
    ApiKeyPrefix {
        prefix: "ghp_",
        rule: ApiKeyRule::AtLeast(20),
    },
    ApiKeyPrefix {
        prefix: "gho_",
        rule: ApiKeyRule::AtLeast(20),
    },
    ApiKeyPrefix {
        prefix: "ghu_",
        rule: ApiKeyRule::AtLeast(20),
    },
    ApiKeyPrefix {
        prefix: "ghs_",
        rule: ApiKeyRule::AtLeast(20),
    },
    ApiKeyPrefix {
        prefix: "ghr_",
        rule: ApiKeyRule::AtLeast(20),
    },
    ApiKeyPrefix {
        prefix: "AKIA",
        rule: ApiKeyRule::ExactAlnum(16),
    },
    ApiKeyPrefix {
        prefix: "ASIA",
        rule: ApiKeyRule::ExactAlnum(16),
    },
    ApiKeyPrefix {
        prefix: "hf_",
        rule: ApiKeyRule::AtLeast(20),
    },
    ApiKeyPrefix {
        prefix: "sk-",
        rule: ApiKeyRule::AtLeast(16),
    },
];

/// The longest known prefix `value` starts with, with its length rule.
pub(crate) fn find(value: &str) -> Option<(&'static str, ApiKeyRule)> {
    PREFIXES
        .iter()
        .find(|entry| value.starts_with(entry.prefix))
        .map(|entry| (entry.prefix, entry.rule))
}
