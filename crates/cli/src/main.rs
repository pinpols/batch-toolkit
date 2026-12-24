use std::path::PathBuf;
use std::process::ExitCode;

use batch_toolkit_core::{
    generate_chk_file, inspect_file, preview_lines, verify_chk_file, FileInspectOptions,
};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "batch-toolkit-cli",
    version,
    about = "批处理大文件离线预检、.chk 校验与流式预览工具"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// 流式巡检大文件（字节数、行数、SHA-256、非法 UTF-8 与列数/定长异常行）
    Inspect {
        file: PathBuf,
        #[arg(long)]
        delimiter: Option<char>,
        #[arg(long)]
        fixed_width: Option<usize>,
        #[arg(long, default_value_t = 50)]
        max_issues: usize,
    },
    /// 生成伴随 .chk 校验文件
    ChkGen {
        file: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// 核验数据文件与 .chk 校验文件一致性
    ChkVerify {
        file: PathBuf,
        #[arg(long)]
        chk: Option<PathBuf>,
    },
    /// 流式预览大文件指定行范围
    Preview {
        file: PathBuf,
        #[arg(long, default_value_t = 1)]
        start: u64,
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Commands::Inspect {
            file,
            delimiter,
            fixed_width,
            max_issues,
        } => {
            let opts = FileInspectOptions {
                delimiter,
                fixed_byte_width: fixed_width,
                max_issues: Some(max_issues),
            };
            match inspect_file(&file, &opts) {
                Ok(report) => {
                    println!("{}", serde_json::to_string_pretty(&report).unwrap());
                    if report.healthy {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(1)
                    }
                }
                Err(err) => {
                    eprintln!("error: {err}");
                    ExitCode::from(2)
                }
            }
        }
        Commands::ChkGen { file, output } => match generate_chk_file(&file, output.as_deref()) {
            Ok((path, manifest)) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "chkPath": path.display().to_string(),
                        "manifest": manifest
                    }))
                    .unwrap()
                );
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::from(2)
            }
        },
        Commands::ChkVerify { file, chk } => match verify_chk_file(&file, chk.as_deref()) {
            Ok(result) => {
                println!("{}", serde_json::to_string_pretty(&result).unwrap());
                if result.valid {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                }
            }
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::from(2)
            }
        },
        Commands::Preview { file, start, limit } => match preview_lines(&file, start, limit) {
            Ok(preview) => {
                println!("{}", serde_json::to_string_pretty(&preview).unwrap());
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::from(2)
            }
        },
    }
}
