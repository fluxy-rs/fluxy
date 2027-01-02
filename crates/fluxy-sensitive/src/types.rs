//! The vocabulary shared by every sensitive-content path.

use serde::{Deserialize, Serialize};

/// How strongly a piece of clipboard text is classified.
///
/// The discriminants are wire values (see `fluxy-proto`) and are stored in
/// reports, so they must not be renumbered. `Unspecified` is for a peer that
/// did not classify the text at all; locally classified text is never
/// `Unspecified`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(i32)]
pub enum SensitivityLevel {
    /// No classification was performed (for example, an older sender).
    Unspecified = 0,
    /// Nothing sensitive was found; the default for a report.
    #[default]
    Normal = 1,
    /// Personal data: card numbers and resident IDs.
    Personal = 2,
    /// High-risk secrets: keys, tokens, credentials, and assignments.
    Secret = 3,
    /// Short-lived codes: OTPs.
    Ephemeral = 4,
}

impl TryFrom<i32> for SensitivityLevel {
    type Error = i32;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Unspecified),
            1 => Ok(Self::Normal),
            2 => Ok(Self::Personal),
            3 => Ok(Self::Secret),
            4 => Ok(Self::Ephemeral),
            other => Err(other),
        }
    }
}

impl From<SensitivityLevel> for i32 {
    fn from(level: SensitivityLevel) -> Self {
        level as i32
    }
}

/// What a sensitive span is.
///
/// The discriminants are wire values (see `fluxy-proto`). `Password`,
/// `Custom`, and `Other` are produced by source markers, manual marking, or
/// custom rules; [`crate::classify`] itself only emits the content-based
/// kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(i32)]
pub enum SensitivityKind {
    /// No kind was identified.
    Unspecified = 0,
    /// A password from a platform source marker: bytes the content rules did
    /// not identify, masked as a whole-value secret.
    Password = 1,
    /// A key with a known provider prefix.
    ApiKey = 2,
    /// A PEM, OpenSSH, or PGP private-key block.
    PrivateKey = 3,
    /// A three-segment JSON Web Token.
    Jwt = 4,
    /// A one-time passcode with nearby context.
    Otp = 5,
    /// A Luhn-valid payment card number.
    BankCard = 6,
    /// A national identity number: Chinese resident ID, Indian Aadhaar, or
    /// Brazilian CPF.
    NationalId = 7,
    /// The password inside a `scheme://user:password@host` URL.
    CredentialUrl = 8,
    /// The value assigned to a secret-looking name.
    SecretAssignment = 9,
    /// A user-defined rule or a manual sensitivity mark.
    Custom = 10,
    /// Anything else marked sensitive.
    Other = 11,
    /// An ISO 13616 international bank account number (IBAN).
    Iban = 12,
    /// A high-entropy token found by the opt-in high-entropy heuristic.
    HighEntropy = 13,
}

impl TryFrom<i32> for SensitivityKind {
    type Error = i32;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Unspecified),
            1 => Ok(Self::Password),
            2 => Ok(Self::ApiKey),
            3 => Ok(Self::PrivateKey),
            4 => Ok(Self::Jwt),
            5 => Ok(Self::Otp),
            6 => Ok(Self::BankCard),
            7 => Ok(Self::NationalId),
            8 => Ok(Self::CredentialUrl),
            9 => Ok(Self::SecretAssignment),
            10 => Ok(Self::Custom),
            11 => Ok(Self::Other),
            12 => Ok(Self::Iban),
            13 => Ok(Self::HighEntropy),
            other => Err(other),
        }
    }
}

impl From<SensitivityKind> for i32 {
    fn from(kind: SensitivityKind) -> Self {
        kind as i32
    }
}

/// How a custom-rule span is rendered by [`crate::apply_masks`].
///
/// Built-in, source-marker, and manual spans normally leave
/// [`SensitiveSpan::mask`] as `None` and use the normal mask for their kind. A
/// built-in fragment clipped by a higher-priority span may carry `Some(Hidden)`
/// when its normal mask would reveal characters at the broken boundary (IBAN,
/// bank card, API key), and a custom rule may choose either style. The
/// serialized shape is the tagged form
/// `{"type":"hidden"}` or `{"type":"keep_ends","head":2,"tail":2}`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MaskStyle {
    /// Replace the whole value with the fixed `[••••••••]` mask.
    #[default]
    Hidden,
    /// Keep the first `head` and last `tail` Unicode characters and hide the
    /// middle with six bullets. A value with at most `head + tail` characters
    /// is hidden completely instead, so a mask never reveals the whole value.
    KeepEnds { head: u8, tail: u8 },
}

/// One classified region of the original text.
///
/// `start` and `end` are byte offsets into the classified text, with `end`
/// exclusive, and always fall on UTF-8 character boundaries. Spans in a
/// report are sorted and never overlap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SensitiveSpan {
    /// Byte offset of the first byte of the span.
    pub start: usize,
    /// Byte offset one past the last byte of the span.
    pub end: usize,
    /// What kind of sensitive content the span holds.
    pub kind: SensitivityKind,
    /// Mask override for this span: chosen by a custom rule, or `Some(Hidden)`
    /// when a built-in fragment was clipped at a boundary where its normal
    /// mask would expose or recompute a prefix/suffix. `None` uses the normal
    /// mask for `kind`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<MaskStyle>,
}

/// The result of classifying one piece of text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SensitivityReport {
    /// Highest severity among the spans; `Normal` when there are none.
    pub level: SensitivityLevel,
    /// Distinct kinds, in the order they first appear in `spans`.
    pub kinds: Vec<SensitivityKind>,
    /// Sorted, non-overlapping spans.
    pub spans: Vec<SensitiveSpan>,
}

impl Default for SensitivityReport {
    fn default() -> Self {
        Self {
            level: SensitivityLevel::Normal,
            kinds: Vec::new(),
            spans: Vec::new(),
        }
    }
}

impl SensitivityReport {
    /// Whether this report describes anything sensitive.
    ///
    /// A report counts as sensitive when its level is anything other than
    /// `Normal`, or when it carries any span.
    pub fn is_sensitive(&self) -> bool {
        self.level != SensitivityLevel::Normal || !self.spans.is_empty()
    }
}
