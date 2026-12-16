//! `check` subcommand

use crate::{
    Application, RUSTIC_APP,
    repository::{OpenRepo, get_global_grouped_snapshots},
    status_err,
};

use abscissa_core::{Command, Runnable, Shutdown};
use anyhow::Result;
use rustic_core::{CheckOptions, repofile::SnapshotFile};

/// `check` subcommand
#[derive(clap::Parser, Command, Debug)]
pub(crate) struct CheckCmd {
    /// Snapshots to check. If none is given, use filter options to filter from all snapshots
    ///
    /// Snapshots can be identified the following ways: "01a2b3c4" or "latest" or "latest~N" (N >= 0)
    #[clap(value_name = "ID")]
    ids: Vec<String>,

    /// Check options
    #[clap(flatten)]
    opts: CheckOptions,

    /// Snapshot to read the checked snapshots over with --read-data-new, instead of the parents their backups recorded (can be specified multiple times)
    #[clap(long, value_name = "SNAPSHOT", requires = "read_data_new")]
    read_data_parent: Vec<String>,
}

impl Runnable for CheckCmd {
    fn run(&self) {
        if let Err(err) = RUSTIC_APP
            .config()
            .repository
            .run_open(|repo| self.inner_run(repo))
        {
            status_err!("{}", err);
            RUSTIC_APP.shutdown(Shutdown::Crash);
        };
    }
}

impl CheckCmd {
    fn inner_run(&self, repo: OpenRepo) -> Result<()> {
        let snaps: Vec<SnapshotFile> = get_global_grouped_snapshots(&repo, &self.ids)?.into();
        if self.opts.read_data_new {
            // BackOtter: the packs each snapshot adds over its parents read in full
            let parents = if self.read_data_parent.is_empty() {
                None
            } else {
                let config = RUSTIC_APP.config();
                Some(repo.get_snapshots_from_strs(&self.read_data_parent, |sn| {
                    config.snapshot_filter.matches(sn)
                })?)
            };
            repo.check_with_snapshots(self.opts, &snaps, parents.as_deref())?
                .is_ok()?;
            return Ok(());
        }
        let trees = snaps.into_iter().map(|snap| snap.tree).collect();
        repo.check_with_trees(self.opts, trees)?.is_ok()?;
        Ok(())
    }
}
