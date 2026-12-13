use omarchy_kids_routines::protocol::{ResponseEnvelope, Session};
use omarchy_kids_routines::storage::default_state_path;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

fn print_usage() {
    eprintln!(
        "omarchy-kids-routines {}\n\
         Usage:\n  \
           omarchy-kids-routines daemon [--state-file PATH]     Run persistent JSON-lines protocol on stdin/stdout\n  \
           omarchy-kids-routines oneshot [--state-file PATH]    Process one JSON request from stdin and exit\n  \
           omarchy-kids-routines bar-summary [--state-file PATH] Print one-shot JSON bar summary\n\n\
         Security: Parent PINs are accepted only via stdin JSON messages, never as CLI arguments.",
        env!("CARGO_PKG_VERSION")
    );
}

fn parse_args(args: &[String]) -> Result<(String, Option<PathBuf>), String> {
    if args.is_empty() {
        return Ok(("daemon".to_string(), None));
    }

    let mut mode = String::new();
    let mut state_file: Option<PathBuf> = None;
    let mut i = 0;

    while i < args.len() {
        let arg = &args[i];
        match arg.as_str() {
            "-h" | "--help" => return Err("help".to_string()),
            "--version" | "-V" => {
                println!("omarchy-kids-routines {}", env!("CARGO_PKG_VERSION"));
                return Err("version".to_string());
            }
            "--pin" | "-p" => {
                return Err(
                    "Refusing PIN as a CLI argument; pass parent PIN only via stdin JSON"
                        .to_string(),
                );
            }
            "--state-file" => {
                i += 1;
                let Some(val) = args.get(i) else {
                    return Err("--state-file requires a path".to_string());
                };
                state_file = Some(PathBuf::from(val));
            }
            "daemon" | "oneshot" | "bar-summary" if mode.is_empty() => {
                mode = arg.clone();
            }
            other => {
                return Err(format!("Unknown argument: {other}"));
            }
        }
        i += 1;
    }

    if mode.is_empty() {
        mode = "daemon".to_string();
    }
    Ok((mode, state_file))
}

fn write_json_line(out: &mut impl Write, resp: &ResponseEnvelope) -> io::Result<()> {
    serde_json::to_writer(&mut *out, resp)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn main() -> ExitCode {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let (mode, state_file) = match parse_args(&raw_args) {
        Ok(parsed) => parsed,
        Err(msg) if msg == "help" => {
            print_usage();
            return ExitCode::SUCCESS;
        }
        Err(msg) if msg == "version" => {
            return ExitCode::SUCCESS;
        }
        Err(msg) => {
            eprintln!("Error: {msg}");
            return ExitCode::from(2);
        }
    };

    let path = match state_file {
        Some(p) => p,
        None => match default_state_path() {
            Ok(p) => p,
            Err(e) => {
                eprintln!("Error: {e}");
                return ExitCode::FAILURE;
            }
        },
    };

    let session_res = if mode == "bar-summary" {
        Session::open_read_only(path)
    } else {
        Session::open(path)
    };
    let mut session = match session_res {
        Ok(s) => s,
        Err(e) => {
            let err = ResponseEnvelope::err(None, "startup_error", e.to_string());
            let mut stdout = io::stdout().lock();
            let _ = write_json_line(&mut stdout, &err);
            return ExitCode::FAILURE;
        }
    };

    let mut stdout = io::stdout().lock();

    match mode.as_str() {
        "bar-summary" => {
            let resp = session.handle_line(r#"{"action":"bar_summary"}"#);
            if write_json_line(&mut stdout, &resp).is_err() {
                return ExitCode::FAILURE;
            }
        }
        "oneshot" => {
            let stdin = io::stdin();
            let mut line = String::new();
            match stdin.lock().read_line(&mut line) {
                Ok(0) => {
                    let err = ResponseEnvelope::err(None, "empty_input", "No request on stdin");
                    let _ = write_json_line(&mut stdout, &err);
                    return ExitCode::FAILURE;
                }
                Ok(_) => {
                    let resp = session.handle_line(line.trim());
                    if write_json_line(&mut stdout, &resp).is_err() {
                        return ExitCode::FAILURE;
                    }
                }
                Err(e) => {
                    let err = ResponseEnvelope::err(None, "io_error", e.to_string());
                    let _ = write_json_line(&mut stdout, &err);
                    return ExitCode::FAILURE;
                }
            }
        }
        "daemon" => {
            let stdin = io::stdin();
            for line_res in stdin.lock().lines() {
                match line_res {
                    Ok(line) => {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let resp = session.handle_line(trimmed);
                        if write_json_line(&mut stdout, &resp).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let err = ResponseEnvelope::err(None, "io_error", e.to_string());
                        let _ = write_json_line(&mut stdout, &err);
                        return ExitCode::FAILURE;
                    }
                }
            }
        }
        _ => unreachable!(),
    }

    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_rejects_pin_argument() {
        let args = vec!["daemon".to_string(), "--pin".to_string(), "1234".to_string()];
        let err = parse_args(&args).unwrap_err();
        assert!(err.contains("Refusing PIN as a CLI argument"));

        let short = vec!["-p".to_string(), "1234".to_string()];
        let err2 = parse_args(&short).unwrap_err();
        assert!(err2.contains("Refusing PIN as a CLI argument"));
    }

    #[test]
    fn cli_parses_modes_and_state_file() {
        let args = vec![
            "oneshot".to_string(),
            "--state-file".to_string(),
            "/tmp/test-state.json".to_string(),
        ];
        let (mode, path) = parse_args(&args).unwrap();
        assert_eq!(mode, "oneshot");
        assert_eq!(path, Some(PathBuf::from("/tmp/test-state.json")));
    }
}
