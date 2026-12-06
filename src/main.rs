//! SigmaOS-partimage — partition/disk image backup, restore, verify.
//!
//! Commands:
//!   save <device|file> <image>     Write a partimage archive
//!   restore <image> <device|file>  Write payload back (digest-checked)
//!   verify <image>                 Check image integrity
//!   verify-device <image> <dev>    Compare image against a live device
//!   info <image>                   Show recorded size and checksum

use std::path::PathBuf;
use std::process::ExitCode;

use sigmaos_partimage as pi;

fn usage() -> ! {
    eprintln!(
        "usage: sigmaos-partimage <command> [args]\n\
         commands:\n\
         \x20 save <src> <image>\n\
         \x20 restore <image> <dst>\n\
         \x20 verify <image>\n\
         \x20 verify-device <image> <device>\n\
         \x20 info <image>"
    );
    std::process::exit(2);
}

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-partimage: {msg}");
    ExitCode::FAILURE
}

fn two_paths(args: &[String], cmd: &str) -> Result<(PathBuf, PathBuf), ExitCode> {
    if args.len() != 3 {
        eprintln!("usage: sigmaos-partimage {cmd} <a> <b>");
        return Err(ExitCode::from(2));
    }
    Ok((PathBuf::from(&args[1]), PathBuf::from(&args[2])))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }
    match args[0].as_str() {
        "save" => match two_paths(&args, "save") {
            Ok((src, dst)) => match pi::save_image(&src, &dst) {
                Ok(info) => {
                    println!(
                        "saved {} bytes (md5 {}) to {}",
                        info.size,
                        info.md5,
                        dst.display()
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            },
            Err(c) => c,
        },
        "restore" => match two_paths(&args, "restore") {
            Ok((img, dst)) => match pi::restore_image(&img, &dst) {
                Ok(n) => {
                    println!("restored {n} bytes to {}", dst.display());
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            },
            Err(c) => c,
        },
        "verify" => {
            if args.len() != 2 {
                eprintln!("usage: sigmaos-partimage verify <image>");
                return ExitCode::from(2);
            }
            match pi::verify_image(&PathBuf::from(&args[1])) {
                Ok(info) => {
                    println!("OK: {} bytes, md5 {}", info.size, info.md5);
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "verify-device" => match two_paths(&args, "verify-device") {
            Ok((img, dev)) => match pi::verify_against(&img, &dev) {
                Ok(true) => {
                    println!("OK: {} matches image", dev.display());
                    ExitCode::SUCCESS
                }
                Ok(false) => fail(format!("{} does not match image", dev.display())),
                Err(e) => fail(e),
            },
            Err(c) => c,
        },
        "info" => {
            if args.len() != 2 {
                eprintln!("usage: sigmaos-partimage info <image>");
                return ExitCode::from(2);
            }
            match pi::verify_image(&PathBuf::from(&args[1])) {
                Ok(info) => {
                    println!("size: {}", info.size);
                    println!("md5:  {}", info.md5);
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        _ => usage(),
    }
}
