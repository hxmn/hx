//! What hx says when the lock would cut the SSH session it was started from:
//! commands to run instead, ready to copy.

use hx_shuttle::preflight::CutSession;
use hx_shuttle::ssh::Destination;

/// Where the suggested ssh command offers its SOCKS proxy.
const PROXY: &str = "127.0.0.1:1080";

/// `args` are the arguments hx was started with, without its own name.
pub fn message(cut: &CutSession, args: &[String], destination: &Destination) -> String {
    let client = &cut.client;
    let problem = format!("this is an SSH session from {client}, which the lock would cut");
    if let Some(exclude) = cut.exclude {
        let command = command(args, &["--exclude".into(), exclude.to_string()]);
        return format!(
            "{problem}\n\n\
             Nothing was changed. This command keeps {client} connected:\n\n    {command}"
        );
    }
    let same = command(args, &[]);
    let port = destination
        .port
        .map_or(String::new(), |port| format!("-p {port} "));
    let target = quote(&destination.target);
    format!(
        "{problem}\n\n\
         Nothing was changed. No flag can keep this session: only clients on a private IPv4\n\
         network that this machine is directly connected to can stay connected.\n\n\
         Safe in this session, a proxy without the lock:\n\n    \
         ssh -N -D {PROXY} {port}{target}\n\n\
         Only programs that use the SOCKS proxy {PROXY} go through the server. Everything\n\
         else still goes out directly.\n\n\
         For the lock, run this in a terminal on the machine's own screen. SSH from {client}\n\
         does not work while it runs:\n\n    \
         {same}"
    )
}

/// The command line of hx with more flags, for a shell.
fn command(args: &[String], more: &[String]) -> String {
    // What follows "--" is no flag.
    let end = args.iter().position(|arg| arg == "--");
    let (before, after) = args.split_at(end.unwrap_or(args.len()));
    let words = before.iter().chain(more).chain(after);
    words.fold("hx".into(), |line, word| line + " " + &quote(word))
}

fn quote(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "@%+=:,./_-".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        word.into()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(String::from).collect()
    }

    fn cut(exclude: Option<&str>) -> CutSession {
        CutSession {
            client: "192.168.1.5".into(),
            exclude: exclude.map(|net| net.parse().unwrap()),
        }
    }

    #[test]
    fn a_session_that_can_be_kept_gets_the_corrected_command() {
        let args = words("shuttle me@vps --restore");
        let text = message(
            &cut(Some("192.168.1.5/32")),
            &args,
            &"me@vps".parse().unwrap(),
        );
        assert!(text.ends_with("\n    hx shuttle me@vps --restore --exclude 192.168.1.5/32"));
        assert!(!text.contains("ssh -N"));
    }

    #[test]
    fn other_sessions_get_a_proxy_and_the_command_for_the_screen() {
        let args = words("shuttle me@vps:2222 --lan");
        let text = message(&cut(None), &args, &"me@vps:2222".parse().unwrap());
        assert!(text.contains("\n    ssh -N -D 127.0.0.1:1080 -p 2222 me@vps\n"));
        assert!(text.ends_with("own screen. SSH from 192.168.1.5\ndoes not work while it runs:\n\n    hx shuttle me@vps:2222 --lan"));
    }

    #[test]
    fn commands_survive_the_shell() {
        let args = ["shuttle", "--exec", "say 'down'; x", "--", "vps"].map(String::from);
        assert_eq!(
            command(&args, &["--lan".into()]),
            r"hx shuttle --exec 'say '\''down'\''; x' --lan -- vps"
        );
        assert_eq!(quote(r"corp\me@vps"), r"'corp\me@vps'");
        assert_eq!(quote(""), "''");
    }
}
