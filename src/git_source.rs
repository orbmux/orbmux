use anyhow::{Context, Result, ensure};

pub fn valid_component(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub fn git_source(source: &str) -> Result<String> {
    ensure!(
        source.len() <= 2048
            && !source.contains(['?', '#', '\\', '%'])
            && !source.contains(|c: char| c.is_control() || c.is_whitespace()),
        "invalid Git source"
    );
    let (host, path) = if let Some(url) = source.strip_prefix("https://") {
        ensure!(
            !url.contains('@'),
            "credentials in HTTPS sources are not allowed"
        );
        url.split_once('/').context("invalid HTTPS source")?
    } else if let Some(url) = source.strip_prefix("ssh://") {
        url.split_once('/').context("invalid SSH source")?
    } else if source.contains('@') {
        source.split_once(':').context("invalid SSH source")?
    } else {
        let (owner, repo) = source
            .split_once('/')
            .context("expected owner/repo, HTTPS or SSH")?;
        let repo = repo.trim_end_matches(".git");
        ensure!(
            !owner.starts_with('-')
                && valid_component(owner)
                && repo.split('.').all(valid_component),
            "invalid GitHub repository"
        );
        return Ok(format!("https://github.com/{owner}/{repo}.git"));
    };
    let host = if let Some((user, host)) = host.split_once('@') {
        ensure!(
            valid_component(user) && !user.starts_with('-'),
            "invalid SSH username"
        );
        host
    } else {
        host
    };
    let host = if let Some((host, port)) = host.split_once(':') {
        ensure!(port.parse::<u16>().is_ok(), "invalid Git port");
        host
    } else {
        host
    };
    ensure!(
        host.split('.').all(valid_component)
            && !host.starts_with('-')
            && !path.is_empty()
            && !path.starts_with('-')
            && path.split('/').all(|p| !matches!(p, "." | ".."))
            && path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/._-~+".contains(&b)),
        "invalid Git source"
    );
    Ok(source.to_owned())
}
