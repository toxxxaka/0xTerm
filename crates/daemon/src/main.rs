fn main() -> anyhow::Result<()> {
    if let Some(arg) = std::env::args().nth(1) {
        match arg.as_str() {
            "-h" | "--help" => {
                println!(
                    "xtermd {} - 0xTerm PTY session daemon\n\nUsage: xtermd\n\nThe daemon is normally started automatically by xterm. Run `xterm --daemon` to start it from the client binary.",
                    env!("CARGO_PKG_VERSION")
                );
                return Ok(());
            }
            "-V" | "--version" => {
                println!("xtermd {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => {}
        }
    }
    xterm_daemon::run()
}
