use super::{path, succeeds, wait_for};
use std::{
    fs,
    path::Path,
    process::{Child, Command, Stdio},
};

// Server mode ignores local destinations. The portable desktop app supports
// them and can run offscreen with its remote service disabled. Never log its
// IPC file, token or the output of its API management commands.
pub(super) struct Desktop<'a> {
    process: Child,
    cli: &'a Path,
    enabled: bool,
}

impl<'a> Desktop<'a> {
    pub(super) fn start(cli: &'a Path) -> Self {
        let process = Command::new(cli.with_file_name("misterdownloadmanager.exe"))
            .arg("--software-drawing")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut app = Self {
            process,
            cli,
            enabled: false,
        };
        let session = path("MDM_DATA_DIR").join("ipc.json");
        wait_for("private MDM instance", 20, || {
            assert!(app.process.try_wait().unwrap().is_none(), "MDM exited");
            fs::read(&session)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                .and_then(|data| data["pid"].as_u64())
                == Some(u64::from(app.process.id()))
        });
        wait_for("desktop MDM API", 25, || {
            assert!(app.process.try_wait().unwrap().is_none(), "MDM exited");
            app.api("on")
        });
        app.enabled = true;
        app
    }

    fn api(&self, state: &str) -> bool {
        succeeds(
            Command::new(self.cli)
                .args(["api", state])
                .stdout(Stdio::null())
                .stderr(Stdio::null()),
            12,
        )
    }
}

impl Drop for Desktop<'_> {
    fn drop(&mut self) {
        if self.enabled {
            self.api("off");
        }
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
