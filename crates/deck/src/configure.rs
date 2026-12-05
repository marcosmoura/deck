//! `deck configure`: sets agents up for deck in one step, installing deck's hooks
//! (`deck hooks`) and then its skill (`deck skills`).

use std::process::ExitCode;

use clap::Args;

use crate::hooks::{self, HookAgent};
use crate::skills::{self, SkillAgent};

#[derive(Debug, Args)]
pub struct ConfigureArgs {
    /// The agents to install the hooks and the skill for.
    #[arg(required_unless_present = "all", conflicts_with = "all", value_enum)]
    agents: Vec<HookAgent>,
    /// Install for every agent.
    #[arg(long)]
    all: bool,
    /// Print what would be written and write nothing.
    #[arg(long)]
    print: bool,
}

pub fn run(args: &ConfigureArgs) -> anyhow::Result<ExitCode> {
    let env = |name: &str| std::env::var(name).ok();
    let agents = if args.all {
        HookAgent::ALL.to_vec()
    } else {
        args.agents.clone()
    };
    // A failed install is an error, so its exit code says nothing more.
    let _ = hooks::install(&agents, args.print, &env)?;
    let agents: Vec<SkillAgent> = agents.into_iter().map(SkillAgent::from).collect();
    skills::install(&agents, args.print, &env)
}
