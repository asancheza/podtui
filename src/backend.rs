use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{ffi::OsString, time::Duration};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Container {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Names")]
    pub names: Vec<String>,
    #[serde(rename = "Image")]
    pub image: String,
    #[serde(rename = "State")]
    pub state: String,
    #[serde(rename = "Status", default)]
    pub status: String,
}

impl Container {
    pub fn name(&self) -> &str {
        self.names.first().map(String::as_str).unwrap_or(&self.id)
    }
}

#[derive(Clone, Debug)]
pub enum Job {
    List,
    Logs(String),
    Inspect(String),
    Start(String),
    Stop(String),
    Restart(String),
    Remove(String),
    Create {
        image: String,
        name: String,
        port: String,
    },
}

pub enum Output {
    Containers(Vec<Container>),
    Detail(String),
    Changed(String),
}

pub struct Podman {
    executable: OsString,
}

impl Default for Podman {
    fn default() -> Self {
        Self {
            executable: "podman".into(),
        }
    }
}

impl Podman {
    #[cfg(test)]
    pub(crate) fn with_executable(executable: OsString) -> Self {
        Self { executable }
    }

    async fn command(&self, args: &[&str], seconds: u64) -> Result<String> {
        let mut child = Command::new(&self.executable)
            .args(args)
            .kill_on_drop(true)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .context("Could not start Podman. Install it and ensure it is on PATH")?;
        let stdout = child.stdout.take().context("Missing Podman stdout")?;
        let stderr = child.stderr.take().context("Missing Podman stderr")?;
        // Bound subprocess output, including errors, without deadlocking either pipe.
        let read = async {
            let mut out = Vec::new();
            let mut err = Vec::new();
            let mut stdout = stdout.take(4 * 1024 * 1024 + 1);
            let mut stderr = stderr.take(4 * 1024 * 1024 + 1);
            tokio::try_join!(stdout.read_to_end(&mut out), stderr.read_to_end(&mut err))?;
            if out.len() > 4 * 1024 * 1024 || err.len() > 4 * 1024 * 1024 {
                bail!("Podman output exceeded 4 MiB");
            }
            let status = child.wait().await?;
            if !status.success() {
                bail!(
                    "podman {}: {}",
                    args[0],
                    String::from_utf8_lossy(&err).trim()
                );
            }
            if args[0] == "logs" && !err.is_empty() {
                if !out.is_empty() && !out.ends_with(b"\n") {
                    out.push(b'\n');
                }
                out.extend_from_slice(b"[stderr]\n");
                out.extend_from_slice(&err);
            }
            String::from_utf8(out).context("Podman returned non-UTF-8 output")
        };
        timeout(Duration::from_secs(seconds), read)
            .await
            .context("Podman timed out; operation outcome is unknown. Refresh before retrying")?
    }

    pub async fn check(&self) -> Result<String> {
        self.command(&["info", "--format", "json"], 20).await
    }

    pub async fn execute(&self, job: &Job) -> Result<Output> {
        match job {
            Job::List => {
                let text = self
                    .command(&["ps", "--all", "--format", "json"], 20)
                    .await?;
                let containers =
                    serde_json::from_str(&text).context("Invalid Podman container JSON")?;
                Ok(Output::Containers(containers))
            }
            Job::Logs(id) => Ok(Output::Detail(
                self.command(&["logs", "--tail", "200", "--", id], 20)
                    .await?,
            )),
            Job::Inspect(id) => Ok(Output::Detail(
                self.command(&["inspect", "--", id], 20).await?,
            )),
            Job::Create { image, name, port } => {
                validate_create(image, name, port)?;
                let mut args = vec!["run", "--detach"];
                if !name.is_empty() {
                    args.extend(["--name", name]);
                }
                if !port.is_empty() {
                    args.extend(["--publish", port]);
                }
                args.extend(["--", image]);
                let id = self.command(&args, 180).await?;
                Ok(Output::Changed(format!("Created {}", id.trim())))
            }
            job => {
                let (action, id) = match job {
                    Job::Start(id) => ("start", id),
                    Job::Stop(id) => ("stop", id),
                    Job::Restart(id) => ("restart", id),
                    Job::Remove(id) => ("rm", id),
                    _ => unreachable!(),
                };
                self.command(&[action, "--", id], 45).await?;
                Ok(Output::Changed(format!("{action} succeeded")))
            }
        }
    }
}

pub fn validate_create(image: &str, name: &str, port: &str) -> Result<()> {
    if image.is_empty() || image.starts_with('-') || image.chars().any(char::is_whitespace) {
        bail!("Image is required and must not contain whitespace or start with '-'");
    }
    if !name.is_empty()
        && (!name.starts_with(|c: char| c.is_ascii_alphanumeric())
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c)))
    {
        bail!("Name must start with a letter or digit and use letters, digits, '_', '.', '-'");
    }
    if !port.is_empty() {
        let parts: Vec<_> = port.split(':').collect();
        if parts.len() != 2
            || parts
                .iter()
                .any(|p| !p.parse::<u16>().is_ok_and(|n| n != 0))
        {
            bail!("Port must be HOST:CONTAINER, with each number between 1 and 65535");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn fake(script: &str) -> (tempfile::TempDir, Podman) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("podman");
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        (
            dir,
            Podman {
                executable: path.into_os_string(),
            },
        )
    }

    #[tokio::test]
    async fn list_reads_podman_json_and_preserves_ids() {
        let (_dir, backend) = fake(
            r#"test "$*" = 'ps --all --format json' || exit 2
printf '%s' '[{"Id":"abc","Names":["web"],"Image":"nginx","State":"running","Status":"Up"}]'"#,
        );
        let Output::Containers(items) = backend.execute(&Job::List).await.unwrap() else {
            panic!()
        };
        assert_eq!(items[0].id, "abc");
        assert_eq!(items[0].name(), "web");
    }

    #[tokio::test]
    async fn create_uses_separate_arguments_and_no_shell() {
        let (_dir, backend) = fake(
            r#"test "$#" = 8 || exit 2
test "$1" = run && test "$2" = --detach && test "$3" = --name &&
test "$4" = web && test "$5" = --publish && test "$6" = 8080:80 &&
test "$7" = -- && test "$8" = docker.io/library/nginx:alpine || exit 3
printf abc"#,
        );
        backend
            .execute(&Job::Create {
                image: "docker.io/library/nginx:alpine".into(),
                name: "web".into(),
                port: "8080:80".into(),
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn errors_and_invalid_json_are_not_empty_successes() {
        let (_dir, backend) = fake("echo 'machine stopped' >&2; exit 125");
        assert!(
            backend
                .execute(&Job::List)
                .await
                .err()
                .unwrap()
                .to_string()
                .contains("machine stopped")
        );
        let (_dir, backend) = fake("printf 'not json'");
        assert!(backend.execute(&Job::List).await.is_err());
    }

    #[tokio::test]
    async fn removal_never_forces_running_containers() {
        let (_dir, backend) = fake("test \"$*\" = 'rm -- abc' || exit 2");
        backend.execute(&Job::Remove("abc".into())).await.unwrap();
    }

    #[tokio::test]
    async fn logs_include_container_stderr() {
        let (_dir, backend) = fake("echo 'normal log'; echo 'error log' >&2");
        let Output::Detail(text) = backend.execute(&Job::Logs("abc".into())).await.unwrap() else {
            panic!()
        };
        assert!(text.contains("normal log"));
        assert!(text.contains("[stderr]\nerror log"));
    }

    #[test]
    fn validates_creation_before_running_podman() {
        for port in ["0:80", "65536:80", "80", "1:2:3", "abc:80"] {
            assert!(validate_create("nginx", "web", port).is_err());
        }
        assert!(validate_create("--privileged", "", "").is_err());
        assert!(validate_create("nginx", "bad name", "").is_err());
        assert!(validate_create("docker.io/library/nginx:alpine", "", "8080:80").is_ok());
    }
}
