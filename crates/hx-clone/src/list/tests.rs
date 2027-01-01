use super::*;

type Answers<'a> = &'a [(&'a str, u16, &'a str)];

fn with_client<T>(link: &str, has_token: bool, answers: Answers, run: impl Fn(&Client) -> T) -> T {
    let token = Token {
        source: crate::token::TokenSource::Login("gh"),
        secret: "x".into(),
    };
    run(&Client {
        profile: &link.parse().unwrap(),
        token: has_token.then_some(&token),
        send: &|path| {
            let answer = answers.iter().find(|(known, ..)| *known == path);
            let (_, status, body) = answer.unwrap_or_else(|| panic!("unexpected request: {path}"));
            Ok((*status, (*body).to_string()))
        },
    })
}

fn github_endpoint(has_token: bool, answers: Answers) -> String {
    with_client("https://github.com/Octocat", has_token, answers, |client| {
        client.github_endpoint().unwrap()
    })
}

#[test]
fn without_a_token_the_public_repositories_are_listed() {
    assert_eq!(
        github_endpoint(false, &[]),
        "/users/Octocat/repos?type=owner"
    );
}

#[test]
fn the_owner_of_the_token_gets_private_repositories_too() {
    let account = (
        "/users/Octocat",
        200,
        r#"{"login":"octocat","type":"User"}"#,
    );
    let own = ("/user", 200, r#"{"login":"octocat","type":"User"}"#);
    let other = ("/user", 200, r#"{"login":"hubot","type":"User"}"#);
    let app = ("/user", 403, r#"{"message":"Resource not accessible"}"#);
    let public = "/users/Octocat/repos?type=owner";
    assert_eq!(
        github_endpoint(true, &[account, own]),
        "/user/repos?affiliation=owner"
    );
    assert_eq!(github_endpoint(true, &[account, other]), public);
    assert_eq!(github_endpoint(true, &[account, app]), public);
}

#[test]
fn an_organization_has_an_endpoint_of_its_own() {
    let account = (
        "/users/Octocat",
        200,
        r#"{"login":"Octocat","type":"Organization"}"#,
    );
    assert_eq!(
        github_endpoint(true, &[account]),
        "/orgs/Octocat/repos?type=all"
    );
}

#[test]
fn pages_are_read_until_one_brings_nothing_new() {
    let first = r#"[{"path":"b","name":"The B","http_url_to_repo":"hb","ssh_url_to_repo":"sb","visibility":"internal"}]"#;
    let second = r#"[{"path":"a","name":"The A","http_url_to_repo":"ha","ssh_url_to_repo":"sa","visibility":"public"}]"#;
    let answers = [
        ("/p?x=1&per_page=100&page=1", 200, first),
        ("/p?x=1&per_page=100&page=2", 200, second),
        ("/p?x=1&per_page=100&page=3", 200, second),
    ];
    let repos = with_client("https://gitlab.com/u", false, &answers, |client| {
        client.read_pages::<GitLabProject>("/p?x=1").unwrap()
    });
    let repo = |name: &str, is_private| RemoteRepository {
        name: name.to_string(),
        https_url: format!("h{name}"),
        ssh_url: format!("s{name}"),
        is_private,
    };
    assert_eq!(repos, [repo("a", false), repo("b", true)]);
}

#[test]
fn a_page_of_github_is_read() {
    let first = r#"[{"name":"a","clone_url":"h","ssh_url":"s","private":true}]"#;
    let answers = [
        ("/p?x=1&per_page=100&page=1", 200, first),
        ("/p?x=1&per_page=100&page=2", 200, "[]"),
    ];
    let repos = with_client("https://github.com/u", false, &answers, |client| {
        client.read_pages::<GitHubRepository>("/p?x=1").unwrap()
    });
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0].https_url, "h");
    assert!(repos[0].is_private);
}
