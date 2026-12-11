//! The shim: what runs as `/usr/bin/sudo`, `/usr/bin/pkexec` and
//! `/usr/bin/su` inside a `sandpad -p root` sandbox. Parses the command line as the program it
//! stands in for would, sends the request to the host over the socket in
//! `$XDG_RUNTIME_DIR`, and exits with the command's status — or fails the
//! way sudo does without a password.

use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use sandpad_askroot::{
    parse_pkexec, parse_su, parse_sudo, request, root_account, AskError, ParseError, Reply,
    Request, SOCKET_NAME,
};

/// Why the shim gives the app no command status.
#[derive(Debug, thiserror::Error)]
enum ShimError {
    #[error(transparent)]
    Parse(#[from] ParseError),
    #[error("only root is available inside the sandbox, not {user}")]
    NotRoot { user: String },
    #[error("usage: {name} [options] command [args...]")]
    Usage { name: &'static str },
    #[error("XDG_RUNTIME_DIR is not set")]
    NoRuntimeDir,
    #[error("root access denied by the sandbox owner")]
    Denied,
    /// The server's own words for a request it could not carry out.
    #[error("{message}")]
    Server { message: String },
    #[error("no root service in this sandbox (it needs `sandpad -p root`)")]
    NoService,
    #[error("cannot reach the sandbox's root service")]
    Unreachable { source: AskError },
}

/// The program the shim stands in for, by the name it was called by.
fn program(argv0: Option<&String>) -> &'static str {
    let name = argv0.and_then(|path| Path::new(path).file_name());
    match name.and_then(|name| name.to_str()) {
        Some("pkexec") => "pkexec",
        Some("su") => "su",
        _ => "sudo",
    }
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().collect();
    let name = program(argv.first());
    match run(name, argv.get(1..).unwrap_or_default()) {
        Ok(status) => status,
        Err(error @ ShimError::Usage { .. }) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("{name}: {:#}", eyre::Report::new(error));
            ExitCode::FAILURE
        }
    }
}

/// The request `name` makes with `args`; the command's status.
fn run(name: &'static str, args: &[String]) -> Result<ExitCode, ShimError> {
    let mut inv = match name {
        "pkexec" => parse_pkexec(args),
        "su" => parse_su(args),
        _ => parse_sudo(args),
    }?;
    let (root_home, root_shell) = root_account();
    if name == "sudo" {
        let caller_shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
        inv.sudo_shell(&root_shell, &caller_shell);
    }
    if let Some(user) = &inv.user {
        if user != "root" && user != "0" && user != "#0" {
            return Err(ShimError::NotRoot { user: user.clone() });
        }
    }
    if inv.argv.is_empty() && !inv.validate && !inv.list {
        return Err(ShimError::Usage { name });
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or(ShimError::NoRuntimeDir)?;
    // a login shell starts in root's home, as sudo -i / su -l would; the
    // sandbox may not have one, then / like a shell with no home
    let cwd = if inv.login {
        if Path::new(&root_home).is_dir() {
            root_home
        } else {
            "/".into()
        }
    } else {
        std::env::current_dir()
            .map(|dir| dir.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "/".into())
    };
    let req = Request {
        argv: inv.argv,
        cwd,
        env: std::env::vars().collect(),
        preserve_env: inv.preserve_env,
        login: inv.login,
    };
    match request(&PathBuf::from(runtime).join(SOCKET_NAME), &req) {
        Ok(Reply::Exited(status)) => {
            if inv.list {
                println!(
                    "User {} may run any command as root inside this sandbox",
                    req.user()
                );
            }
            Ok(ExitCode::from(status.to_le_bytes()[0]))
        }
        Ok(Reply::Denied) => Err(ShimError::Denied),
        Ok(Reply::Error(message)) => Err(ShimError::Server { message }),
        Err(AskError::Connect { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
            Err(ShimError::NoService)
        }
        Err(source) => Err(ShimError::Unreachable { source }),
    }
}
