//! One background thread for shell indexing, icon extraction and file scanning.
//! It sleeps in `recv` while there is nothing to do.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use orb_core::search::Item;
use orb_core::system::InstalledApp;
use orb_platform_windows::{IconImage, Waker, init_com, installed_apps, load_icon};

pub enum Job {
    IndexApps,
    ScanFiles(Vec<PathBuf>),
    Icon(String),
}

pub enum Done {
    Apps(Vec<InstalledApp>),
    Files(Vec<Item>),
    Icon(String, IconImage),
}

pub struct Worker {
    jobs: Sender<Job>,
    results: Receiver<Done>,
}

impl Worker {
    pub fn start(waker: Waker) -> anyhow::Result<Self> {
        let (jobs, inbox) = channel::<Job>();
        let (outbox, results) = channel::<Done>();
        thread::Builder::new()
            .name("orb-worker".into())
            .spawn(move || {
                init_com();
                for job in inbox {
                    let done = match job {
                        Job::IndexApps => match installed_apps() {
                            Ok(apps) => Done::Apps(apps),
                            Err(error) => {
                                tracing::warn!(%error, "application index failed");
                                Done::Apps(Vec::new())
                            }
                        },
                        Job::ScanFiles(roots) => Done::Files(orb_launcher::scan_files(&roots)),
                        Job::Icon(source) => {
                            let image = load_icon(&source, 48).unwrap_or_default();
                            Done::Icon(source, image)
                        }
                    };
                    if outbox.send(done).is_err() {
                        break;
                    }
                    waker.wake();
                }
            })?;
        Ok(Self { jobs, results })
    }

    pub fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
    }

    pub fn try_receive(&self) -> Option<Done> {
        self.results.try_recv().ok()
    }
}
