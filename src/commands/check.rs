//! `check` subcommand

use crate::{
    Application, RUSTIC_APP,
    repository::{OpenRepo, get_global_grouped_snapshots},
    status_err,
};

use std::{
    collections::BTreeSet,
    io::Read,
    path::{Path, PathBuf},
};

use abscissa_core::{Command, Runnable, Shutdown};
use anyhow::{Context, Result, bail};
use rustic_core::{
    CheckOptions,
    repofile::{PackId, SnapshotFile},
};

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

    /// Read in full exactly the pack PACK (its whole ID) and no other pack: a named pack the index or the repository lacks is an error (can be specified multiple times, and with --read-data-packs-from)
    #[clap(
        long,
        value_name = "PACK",
        requires = "read_data",
        conflicts_with_all = ["read_data_new", "read_data_subset"]
    )]
    read_data_pack: Vec<PackId>,

    /// Read in full exactly the packs FILE names (whole IDs, separated by white space; "-" reads standard input) and no other pack, as --read-data-pack
    #[clap(
        long,
        value_name = "FILE",
        requires = "read_data",
        conflicts_with_all = ["read_data_new", "read_data_subset"]
    )]
    read_data_packs_from: Option<PathBuf>,
}

/// BackOtter: the whole pack IDs in TEXT (white space between them).
fn parse_pack_ids(text: &str, from: &str) -> Result<Vec<PackId>> {
    text.split_whitespace()
        .map(|word| {
            word.parse::<PackId>()
                .map_err(|err| anyhow::anyhow!("{err}"))
                .with_context(|| format!("{from}: {word:?} isn't a whole pack ID"))
        })
        .collect()
}

/// BackOtter: the packs `--read-data-packs-from FILE` names.
fn read_pack_ids(file: &Path) -> Result<Vec<PackId>> {
    let mut text = String::new();
    let from = if file == Path::new("-") {
        _ = std::io::stdin()
            .read_to_string(&mut text)
            .context("reading pack IDs from standard input")?;
        "standard input".to_string()
    } else {
        text = std::fs::read_to_string(file)
            .with_context(|| format!("reading pack IDs from {}", file.display()))?;
        file.display().to_string()
    };
    let ids = parse_pack_ids(&text, &from)?;
    if ids.is_empty() {
        bail!("{from} names no pack");
    }
    Ok(ids)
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
        // BackOtter: --read-data-pack, --read-data-packs-from
        let mut named: BTreeSet<PackId> = self.read_data_pack.iter().copied().collect();
        if let Some(file) = &self.read_data_packs_from {
            named.extend(read_pack_ids(file)?);
        }
        let snaps: Vec<SnapshotFile> = get_global_grouped_snapshots(&repo, &self.ids)?.into();
        if !named.is_empty() {
            let named: Vec<PackId> = named.into_iter().collect();
            let trees = snaps.into_iter().map(|snap| snap.tree).collect();
            repo.check_with_packs(self.opts, trees, &named)?.is_ok()?;
            return Ok(());
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    const A: &str = "58e6d50e46218b9aa5f58b62ee74ac5c2198bea560ccca33c48aa8ba4e1d7a01";
    const B: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    /// `check` as rustic's own command line gives it (`--no-cache`, which
    /// `--trust-cache` conflicts with, is a global option there).
    #[derive(clap::Parser, Debug)]
    struct Cli {
        #[clap(long)]
        no_cache: bool,
        #[clap(flatten)]
        check: CheckCmd,
    }

    fn parse(args: &[&str]) -> Result<CheckCmd, clap::Error> {
        Cli::try_parse_from(std::iter::once("check").chain(args.iter().copied()))
            .map(|cli| cli.check)
    }

    #[test]
    fn read_data_pack_args() {
        let cmd = parse(&["--read-data", "--read-data-pack", A, "--read-data-pack", B]).unwrap();
        assert_eq!(
            cmd.read_data_pack,
            [A.parse::<PackId>().unwrap(), B.parse::<PackId>().unwrap()]
        );
        let cmd = parse(&["--read-data", "--read-data-packs-from", "-"]).unwrap();
        assert_eq!(cmd.read_data_packs_from, Some(PathBuf::from("-")));
        // --read-data-subset's default doesn't conflict
        assert!(parse(&["--read-data", "--read-data-pack", A]).is_ok());

        for bad in [
            &["--read-data-pack", A][..],
            &["--read-data-packs-from", "/x"],
            &["--read-data", "--read-data-pack", &A[..8]],
            &["--read-data", "--read-data-pack", "latest"],
            &["--read-data", "--read-data-new", "--read-data-pack", A],
            &[
                "--read-data",
                "--read-data-subset=1/7",
                "--read-data-pack",
                A,
            ],
            &[
                "--read-data",
                "--read-data-new",
                "--read-data-packs-from",
                "/x",
            ],
            &[
                "--read-data",
                "--read-data-subset=all",
                "--read-data-packs-from",
                "/x",
            ],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn pack_ids_from_text() {
        let ids = parse_pack_ids(&format!("{A}\n\n  {B} {A}\r\n"), "f").unwrap();
        assert_eq!(ids.len(), 3);
        assert_eq!(ids[1], B.parse::<PackId>().unwrap());
        assert!(parse_pack_ids("", "f").unwrap().is_empty());
        let err = parse_pack_ids(&format!("{A}\n{}\n", &A[..8]), "f").unwrap_err();
        assert!(
            format!("{err:#}").contains("isn't a whole pack ID"),
            "{err:#}"
        );
        assert!(parse_pack_ids(&format!("PackId({A})"), "f").is_err());
    }

    #[test]
    fn pack_ids_from_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("packs");
        std::fs::write(&f, format!("{A}\n{B}\n")).unwrap();
        assert_eq!(read_pack_ids(&f).unwrap().len(), 2);
        std::fs::write(&f, "\n \n").unwrap();
        assert!(format!("{:#}", read_pack_ids(&f).unwrap_err()).contains("names no pack"));
        assert!(read_pack_ids(&dir.path().join("none")).is_err());
    }
}
