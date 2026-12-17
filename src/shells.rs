use anyhow::Result;
use portable_pty::CommandBuilder;
use std::path::Path;

pub fn integrate(command: &mut CommandBuilder, shell: &Path) -> Result<()> {
    match shell
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "zsh" => {
            // Zsh looks up its startup files via ZDOTDIR. Keep the user's
            // startup files intact, including a custom ZDOTDIR in .zshenv.
            let bridge = crate::prompt::path()?.with_file_name("zsh-integration");
            for (file, text) in [
                (".zshenv", include_str!("shells/zshenv")),
                (".zshrc", include_str!("shells/zshrc")),
            ] {
                let target = bridge.join(file);
                if std::fs::read_to_string(&target).as_deref().ok() != Some(text) {
                    crate::session::atomic(&target, text.as_bytes())?;
                }
            }
            if let Some(dir) = command.get_env("ZDOTDIR").map(ToOwned::to_owned) {
                command.env("XTERM_ORIGINAL_ZDOTDIR", dir);
            } else {
                command.env_remove("XTERM_ORIGINAL_ZDOTDIR");
            }
            command.env("ZDOTDIR", bridge);
        }
        "fish" => command.args(["--init-command", include_str!("shells/init.fish")]),
        "pwsh" | "powershell" | "powershell.exe" | "pwsh.exe" => {
            command.args(["-NoExit", "-Command", include_str!("shells/init.ps1")])
        }
        _ => {}
    }
    Ok(())
}
