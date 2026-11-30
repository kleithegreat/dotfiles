use super::{Target, vscode};

/// A VS Code fork: same settings, same base, same extension ids (from Open VSX).
pub const TARGET: Target = Target::concat(
    "antigravity_ide",
    vscode::TARGET.state_keys,
    "~/.config/Antigravity IDE/User/settings.json",
    "bases/vscode.json",
    vscode::generate,
)
.persist(|colors, _| vscode::enable_theme_extensions(colors, "~/.config/Antigravity IDE/User"));
