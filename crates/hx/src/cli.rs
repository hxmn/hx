use clap::Parser;

#[derive(Debug, Parser)]
#[command(
    name = "hx",
    version,
    about = "Hyper eXperience: automation for routine developer-environment tasks",
    arg_required_else_help = true
)]
pub struct Cli {
    /// Print the changelog entry for this version and exit
    #[arg(long, conflicts_with = "full_changelog")]
    pub changelog: bool,

    /// Print the complete changelog and exit
    #[arg(long)]
    pub full_changelog: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn clap_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
