//! Clipboard custom-rule management commands' backing methods.

use serde::{Deserialize, Serialize};

use super::*;
use fluxy_app::config::prepare_custom_rules;
use fluxy_sensitive::{CustomRule, RuleError, validate_custom_rules};

/// Version of the exported rule file envelope.
const RULES_FILE_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct RulesFile {
    version: u32,
    rules: Vec<ClipboardCustomRule>,
}

/// Lenient shape for imported rules: missing optional fields take their defaults,
/// and a missing id is filled later by `prepare_custom_rules`.
#[derive(Debug, Deserialize)]
struct ImportRule {
    #[serde(default)]
    id: String,
    name: String,
    pattern: String,
    #[serde(default)]
    mode: ClipboardRuleMatch,
    #[serde(default)]
    case_sensitive: bool,
    kind: ClipboardSensitivityKind,
    #[serde(default)]
    mask: ClipboardRuleMask,
    #[serde(default = "import_rule_enabled")]
    enabled: bool,
    #[serde(default)]
    priority: i32,
}

fn import_rule_enabled() -> bool {
    true
}

impl From<ImportRule> for ClipboardCustomRule {
    fn from(rule: ImportRule) -> Self {
        Self {
            id: rule.id,
            name: rule.name,
            pattern: rule.pattern,
            mode: rule.mode,
            case_sensitive: rule.case_sensitive,
            kind: rule.kind,
            mask: rule.mask,
            enabled: rule.enabled,
            priority: rule.priority,
        }
    }
}

fn rule_invalid(message: impl Into<String>) -> IpcError {
    IpcError {
        code: "clipboard_rule_invalid".into(),
        code_number: 4308,
        message: message.into(),
        retryable: false,
    }
}

fn validation_error(error: RuleError) -> IpcError {
    // `RuleError::index` is zero-based; people count rules from one.
    rule_invalid(format!("Rule {}: {}", error.index + 1, error.message))
}

fn parse_rule_file(json: &str) -> Result<Vec<ClipboardCustomRule>, IpcError> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|error| rule_invalid(format!("Invalid rules JSON: {error}")))?;
    let rules_value = match value {
        serde_json::Value::Array(_) => value,
        serde_json::Value::Object(mut map) => {
            let version = map
                .get("version")
                .and_then(serde_json::Value::as_u64)
                .ok_or_else(|| rule_invalid("The rule file needs a numeric version field."))?;
            if version != u64::from(RULES_FILE_VERSION) {
                return Err(rule_invalid(format!(
                    "Unsupported rule file version {version}; expected {RULES_FILE_VERSION}."
                )));
            }
            map.remove("rules")
                .ok_or_else(|| rule_invalid("The rule file needs a rules array."))?
        }
        _ => {
            return Err(rule_invalid(
                "The rule file must be a JSON object with a rules array, or a bare array.",
            ));
        }
    };
    let imported = serde_json::from_value::<Vec<ImportRule>>(rules_value)
        .map_err(|error| rule_invalid(format!("Invalid rule entry: {error}")))?;
    Ok(imported
        .into_iter()
        .map(ClipboardCustomRule::from)
        .collect())
}

impl AppState {
    /// The saved custom rules, in their stored order.
    pub fn clipboard_rules(&self) -> Result<Vec<ClipboardCustomRule>, IpcError> {
        let engine = self.lock_engine()?;
        Ok(engine
            .config()
            .clipboard_custom_rules
            .iter()
            .cloned()
            .map(ClipboardCustomRule::from)
            .collect())
    }

    /// Validate and persist a complete rule list. Ids are filled when empty or
    /// duplicated and names trimmed before validation; on any validation or
    /// save error the previous list remains in force.
    pub fn save_clipboard_rules(
        &self,
        rules: Vec<ClipboardCustomRule>,
    ) -> Result<Vec<ClipboardCustomRule>, IpcError> {
        let converted: Vec<CustomRule> = rules.into_iter().map(CustomRule::from).collect();
        let prepared = prepare_custom_rules(converted);
        validate_custom_rules(&prepared).map_err(validation_error)?;
        let saved = {
            let mut engine = self.lock_engine()?;
            engine.set_clipboard_custom_rules(prepared)?
        };
        self.hub.bump_snapshot();
        Ok(saved
            .clipboard_custom_rules
            .into_iter()
            .map(ClipboardCustomRule::from)
            .collect())
    }

    /// Import a rules file and replace the saved list with it. Accepts the
    /// exported `{ "version": 1, "rules": [...] }` envelope or a bare array.
    pub fn import_clipboard_rules(&self, json: &str) -> Result<Vec<ClipboardCustomRule>, IpcError> {
        let rules = parse_rule_file(json)?;
        self.save_clipboard_rules(rules)
    }

    /// Serialize the saved rules as the versioned import/export envelope.
    pub fn export_clipboard_rules(&self) -> Result<String, IpcError> {
        let file = RulesFile {
            version: RULES_FILE_VERSION,
            rules: self.clipboard_rules()?,
        };
        serde_json::to_string_pretty(&file)
            .map_err(|error| IpcError::internal(format!("cannot encode rules: {error}")))
    }
}
