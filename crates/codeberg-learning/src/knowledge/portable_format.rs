//! Portable memory pack format selection, opt-in gate, and serialization.

use crate::error::LearningError;
use crate::knowledge::portable_markdown::render_portable_markdown;
use crate::knowledge::portable_types::PortableMemoryPack;
use crate::settings::LearningSettings;
use crate::traits::PortablePack;

const PORTABLE_DISABLED_MESSAGE: &str =
    "Portable memory is off. Turn on Share memory with other agents in Settings -> Learning.";

/// Output format for portable memory export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortableFormat {
    Markdown,
    Json,
}

impl PortableFormat {
    pub fn parse(raw: &str) -> Result<Self, LearningError> {
        match raw.trim() {
            "" | "markdown" | "md" => Ok(Self::Markdown),
            "json" => Ok(Self::Json),
            _ => Err(LearningError::InvalidInput(
                "format must be markdown or json".into(),
            )),
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Markdown => "text/markdown; charset=utf-8",
            Self::Json => "application/json; charset=utf-8",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Json => "json",
        }
    }
}

/// Ensures portable memory sharing is opted in, returning HTTP 409 `Conflict` otherwise.
pub fn ensure_portable_active(settings: &LearningSettings) -> Result<(), LearningError> {
    if settings.enabled && settings.knowledge && settings.portable {
        Ok(())
    } else {
        Err(LearningError::Conflict(PORTABLE_DISABLED_MESSAGE.into()))
    }
}

/// Exports `pack` into the wire `PortablePack` payload (`markdown` or `json`).
pub fn format_portable_pack(
    pack: &PortableMemoryPack,
    format: PortableFormat,
) -> Result<PortablePack, LearningError> {
    let body = match format {
        PortableFormat::Json => {
            let mut text = serde_json::to_string_pretty(pack)
                .map_err(|err| LearningError::Storage(err.to_string()))?;
            text.push('\n');
            text.into_bytes()
        }
        PortableFormat::Markdown => render_portable_markdown(pack, "Codeberg memory").into_bytes(),
    };

    Ok(PortablePack {
        content_type: format.content_type(),
        extension: format.extension(),
        body,
    })
}
