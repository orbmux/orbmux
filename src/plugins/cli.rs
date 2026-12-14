use super::paths::Roots;
use anyhow::Result;

#[derive(clap::Args)]
pub struct PlugArgs {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Check client paths and local tools.
    Health,
}

pub fn run(args: PlugArgs, roots: Roots) -> Result<()> {
    match args.action {
        Action::Health => {
            println!(
                "Config  {}\nData    {}\nState   {}",
                roots.config.display(),
                roots.data.display(),
                roots.state.display()
            );
            match std::process::Command::new("git").arg("--version").output() {
                Ok(out) if out.status.success() => {
                    print!("{}", String::from_utf8_lossy(&out.stdout))
                }
                _ => println!("git unavailable"),
            }
            Ok(())
        }
    }
}
