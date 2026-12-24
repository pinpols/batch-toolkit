//! 纯本地、零后端耦合的批处理大文件流式预检与校验核心库。

pub mod inspect;
pub mod sample;
pub mod sidecar;

pub use inspect::{inspect_file, FileInspectOptions, FileInspectReport, LineIssue};
pub use sample::{preview_lines, FilePreview};
pub use sidecar::{generate_chk_file, verify_chk_file, ChkManifest, ChkVerifyResult};
