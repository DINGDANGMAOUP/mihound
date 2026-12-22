use mihound::core::ErrorCode;
use mihound::MihomoError;

struct ErrorHintRule {
    code: ErrorCode,
    hint: &'static str,
}

const ERROR_HINT_RULES: &[ErrorHintRule] = &[
    ErrorHintRule {
        code: ErrorCode::InvalidExternalController,
        hint: "expected formats: 127.0.0.1:9090 | :9090 | http://host:9090 | https://host:9090 | /path/to/mihomo.sock | unix:///path/to/mihomo.sock",
    },
    ErrorHintRule {
        code: ErrorCode::InvalidProfileName,
        hint: "profile can only include letters, numbers, '.', '_' and '-'",
    },
    ErrorHintRule {
        code: ErrorCode::InvalidVersion,
        hint: "version can only include letters, numbers, '.', '_', '-' and '+'",
    },
];

fn hint_for_error_code(code: ErrorCode) -> Option<&'static str> {
    ERROR_HINT_RULES
        .iter()
        .find(|rule| rule.code == code)
        .map(|rule| rule.hint)
}

pub fn format_cli_error(err: &anyhow::Error) -> String {
    if let Some(MihomoError::Config(msg) | MihomoError::Version(msg)) =
        err.downcast_ref::<MihomoError>()
    {
        let plain = msg.message.clone();
        let hint = msg.code.and_then(hint_for_error_code);
        if let Some(hint) = hint {
            return format!("Error: {}\nHint: {}", plain, hint);
        }
        return format!("Error: {}", plain);
    }
    format!("Error: {}", err)
}
