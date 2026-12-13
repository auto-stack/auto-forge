//! CLI parsing and validation for `auto-forge.exe`.

use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CliError {
    #[error("missing required value for `{0}`")]
    MissingValue(&'static str),

    #[error("invalid integer for `{flag}`: `{value}`")]
    InvalidInt { flag: &'static str, value: String },

    #[error("unknown CLI flag `{0}`")]
    UnknownFlag(String),
}

#[derive(Clone, Debug)]
pub struct StudioCliArgs {
    pub project: Option<PathBuf>,
    pub home: Option<PathBuf>,
    pub smoke_frames: Option<u64>,
    pub smoke_out: Option<PathBuf>,
    pub report: Option<PathBuf>,
    pub script: Option<PathBuf>,
    pub replay_provider: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
}

impl StudioCliArgs {
    pub fn parse<I, S>(args: I) -> Result<Self, CliError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut iter = args.into_iter().map(Into::into);
        let _exe = iter.next();

        let mut project: Option<PathBuf> = None;
        let mut home: Option<PathBuf> = None;
        let mut smoke_frames: Option<u64> = None;
        let mut smoke_out: Option<PathBuf> = None;
        let mut report: Option<PathBuf> = None;
        let mut script: Option<PathBuf> = None;
        let mut replay_provider: Option<PathBuf> = None;
        let mut width: u32 = 1024;
        let mut height: u32 = 640;

        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--project" => {
                    let val = iter.next().ok_or(CliError::MissingValue("--project"))?;
                    project = Some(PathBuf::from(val));
                }
                "--home" => {
                    let val = iter.next().ok_or(CliError::MissingValue("--home"))?;
                    home = Some(PathBuf::from(val));
                }
                "--smoke-frames" => {
                    let val = iter
                        .next()
                        .ok_or(CliError::MissingValue("--smoke-frames"))?;
                    let parsed = val.parse::<u64>().map_err(|_| CliError::InvalidInt {
                        flag: "--smoke-frames",
                        value: val,
                    })?;
                    smoke_frames = Some(parsed.max(1));
                }
                "--smoke-out" => {
                    let val = iter.next().ok_or(CliError::MissingValue("--smoke-out"))?;
                    smoke_out = Some(PathBuf::from(val));
                }
                "--report" => {
                    let val = iter.next().ok_or(CliError::MissingValue("--report"))?;
                    report = Some(PathBuf::from(val));
                }
                "--script" => {
                    let val = iter.next().ok_or(CliError::MissingValue("--script"))?;
                    script = Some(PathBuf::from(val));
                }
                "--replay-provider" => {
                    let val = iter
                        .next()
                        .ok_or(CliError::MissingValue("--replay-provider"))?;
                    replay_provider = Some(PathBuf::from(val));
                }
                "--width" => {
                    let val = iter.next().ok_or(CliError::MissingValue("--width"))?;
                    width = val
                        .parse::<u32>()
                        .map_err(|_| CliError::InvalidInt {
                            flag: "--width",
                            value: val,
                        })?
                        .max(320);
                }
                "--height" => {
                    let val = iter.next().ok_or(CliError::MissingValue("--height"))?;
                    height = val
                        .parse::<u32>()
                        .map_err(|_| CliError::InvalidInt {
                            flag: "--height",
                            value: val,
                        })?
                        .max(240);
                }
                other => return Err(CliError::UnknownFlag(other.to_string())),
            }
        }

        Ok(Self {
            project,
            home,
            smoke_frames,
            smoke_out,
            report,
            script,
            replay_provider,
            width,
            height,
        })
    }
}
