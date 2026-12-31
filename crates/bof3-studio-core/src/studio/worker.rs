//! Non-blocking background worker thread for ComfyUI, chaiNNer/CLI hooks, exports, and compaction.
//!
//! Keeps the UI thread responsive (60+ fps) and enforces clean thread shutdown in `Drop`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

use serde_json::Value;

use crate::pack::{PackOptions, export_layered_pack_pk4, sync_to_dev_mods_dir};
use crate::studio::layers::LayerStack;
use crate::studio::state::JobState;
use crate::workflow::{ComfyClient, run_cli_hook};
use crate::workspace::Workspace;

/// Work item executed on the background Studio worker thread.
pub enum JobKind {
    ComfyUiPrompt { host_port: String, prompt: Value },
    ChainnerCli { program: String, args: Vec<String> },
    ExportPackPk4 { workspace_root: PathBuf, stack: LayerStack, out_path: PathBuf, options: PackOptions },
    DevHotReloadSync { workspace_root: PathBuf, stack: LayerStack, mods_root: PathBuf, options: PackOptions },
    WorkspaceCompact { workspace_root: PathBuf },
}

/// Progress or completion event emitted by the background worker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JobEvent {
    pub id: u64,
    pub state: JobState,
    pub output: Option<String>,
}

/// Tracked background job entry displayed by Studio UI panels.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JobRecord {
    pub id: u64,
    pub label: String,
    pub state: JobState,
    pub output: Option<String>,
}

enum WorkerMsg {
    Run { id: u64, kind: Box<JobKind>, cancelled: Arc<AtomicBool> },
    Shutdown,
}

/// Off-UI worker thread with validated `JobState` FSM transitions and non-blocking polling.
pub struct StudioWorker {
    tx: Option<mpsc::Sender<WorkerMsg>>,
    rx: mpsc::Receiver<JobEvent>,
    handle: Option<JoinHandle<()>>,
    next_id: u64,
    jobs: Vec<JobRecord>,
    cancel_flags: BTreeMap<u64, Arc<AtomicBool>>,
}

impl Default for StudioWorker {
    fn default() -> Self {
        Self::spawn()
    }
}

impl StudioWorker {
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerMsg>();
        let (evt_tx, evt_rx) = mpsc::channel::<JobEvent>();
        let handle = thread::Builder::new().name("studio-worker".into()).spawn(move || worker_loop(cmd_rx, evt_tx)).ok();
        Self { tx: cmd_tx.into(), rx: evt_rx, handle, next_id: 1, jobs: Vec::new(), cancel_flags: BTreeMap::new() }
    }

    /// Enqueues a job for background execution and returns its unique identifier.
    pub fn submit(&mut self, label: impl Into<String>, kind: JobKind) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        self.jobs.push(JobRecord { id, label: label.into(), state: JobState::Queued, output: None });
        self.cancel_flags.insert(id, cancelled.clone());
        if let Some(tx) = &self.tx {
            let _ = tx.send(WorkerMsg::Run { id, kind: Box::new(kind), cancelled });
        }
        id
    }

    /// Requests cooperative cancellation for a queued or running job.
    pub fn cancel(&mut self, id: u64) -> bool {
        let Some(flag) = self.cancel_flags.get(&id) else {
            return false;
        };
        flag.store(true, Ordering::Release);
        true
    }

    /// Drains all pending worker events without blocking the UI thread.
    pub fn poll(&mut self) -> Vec<JobEvent> {
        let mut drained = Vec::new();
        while let Ok(evt) = self.rx.try_recv() {
            if let Some(rec) = self.jobs.iter_mut().find(|j| j.id == evt.id)
                && rec.state.transition_to(evt.state.clone()).is_ok()
            {
                if evt.output.is_some() {
                    rec.output.clone_from(&evt.output);
                }
                if rec.state.is_terminal() {
                    self.cancel_flags.remove(&evt.id);
                }
            }
            drained.push(evt);
        }
        drained
    }

    pub fn jobs(&self) -> &[JobRecord] {
        &self.jobs
    }

    pub fn active_count(&self) -> usize {
        self.jobs.iter().filter(|j| !j.state.is_terminal()).count()
    }
}

impl Drop for StudioWorker {
    fn drop(&mut self) {
        for flag in self.cancel_flags.values() {
            flag.store(true, Ordering::Release);
        }
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(WorkerMsg::Shutdown);
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn worker_loop(rx: mpsc::Receiver<WorkerMsg>, tx: mpsc::Sender<JobEvent>) {
    while let Ok(msg) = rx.recv() {
        match msg {
            WorkerMsg::Shutdown => break,
            WorkerMsg::Run { id, kind, cancelled } => {
                if cancelled.load(Ordering::Acquire) {
                    let _ = tx.send(JobEvent { id, state: JobState::Cancelled, output: None });
                    continue;
                }
                let _ = tx.send(JobEvent { id, state: JobState::Running { progress_pct: 10 }, output: None });
                let result = execute_job(*kind);
                let final_evt = if cancelled.load(Ordering::Acquire) {
                    JobEvent { id, state: JobState::Cancelled, output: None }
                } else {
                    match result {
                        Ok(output) => JobEvent { id, state: JobState::Succeeded, output: Some(output) },
                        Err(error) => JobEvent { id, state: JobState::Failed { error }, output: None },
                    }
                };
                let _ = tx.send(final_evt);
            }
        }
    }
}

fn execute_job(kind: JobKind) -> Result<String, String> {
    match kind {
        JobKind::ComfyUiPrompt { host_port, prompt } => {
            let client = ComfyClient::new(&host_port);
            client.queue_prompt(&prompt)
        }
        JobKind::ChainnerCli { program, args } => run_cli_hook(&program, &args),
        JobKind::ExportPackPk4 { workspace_root, stack, out_path, options } => {
            let ws = Workspace::open_or_create(&workspace_root)?;
            let report = export_layered_pack_pk4(&ws, &stack, &out_path, &options)?;
            Ok(format!("exported {} files ({} bytes)", report.file_count, report.total_bytes))
        }
        JobKind::DevHotReloadSync { workspace_root, stack, mods_root, options } => {
            let ws = Workspace::open_or_create(&workspace_root)?;
            let report = sync_to_dev_mods_dir(&ws, &stack, &mods_root, &options)?;
            Ok(format!("synced {} files ({} stale removed)", report.written_files, report.removed_stale_files))
        }
        JobKind::WorkspaceCompact { workspace_root } => {
            let ws = Workspace::open_or_create(&workspace_root)?;
            let removed = ws.compact()?;
            Ok(format!("compacted {removed} orphan blobs"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    fn wait_for_terminal(worker: &mut StudioWorker, id: u64) -> JobRecord {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let _ = worker.poll();
            if let Some(job) = worker.jobs().iter().find(|j| j.id == id && j.state.is_terminal()) {
                return job.clone();
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("job {id} did not reach terminal state in time");
    }

    #[test]
    fn worker_executes_comfyui_prompt_against_mock_server() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr").to_string();
        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 4096];
            let mut seen = Vec::new();
            loop {
                match sock.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        seen.extend_from_slice(&buf[..n]);
                        if let Some(pos) = seen.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&seen[..pos]);
                            let cl = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                            if seen.len() >= pos + 4 + cl {
                                break;
                            }
                        }
                    }
                }
            }
            let body = r#"{"prompt_id":"studio-job-42"}"#;
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            sock.write_all(resp.as_bytes()).expect("write");
            let _ = sock.flush();
            let _ = sock.shutdown(std::net::Shutdown::Write);
        });

        let mut worker = StudioWorker::spawn();
        let id = worker.submit("ComfyUI upscale", JobKind::ComfyUiPrompt { host_port: addr, prompt: json!({"prompt": {}}) });
        let done = wait_for_terminal(&mut worker, id);
        assert_eq!(done.state, JobState::Succeeded);
        assert!(done.output.unwrap_or_default().contains("studio-job-42"));
        assert_eq!(worker.active_count(), 0);
        server.join().expect("server join");
    }

    #[test]
    fn worker_reports_failure_and_joins_cleanly_on_drop() {
        let mut worker = StudioWorker::spawn();
        let id = worker.submit("Bad CLI", JobKind::ChainnerCli { program: "definitely-nonexistent-studio-binary".into(), args: Vec::new() });
        let done = wait_for_terminal(&mut worker, id);
        assert!(matches!(done.state, JobState::Failed { .. }));
        drop(worker);
    }
}
