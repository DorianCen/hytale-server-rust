// Ported from: build-299
// `builtin/WorldGenerator/.../AssetGeneratorReloadCoordinator.java` and
// `CoreServer/.../worldgen/provider/StagedWorldGenProvider.java`.
//! Candidate build/install/rollback and coalesced asset-reload scheduling.

use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::chunk::chunk_generator::ChunkGenerator;
use crate::world_gen_provider::WorldGenLoadError;

/// The completion callback passed to a rebuild task.
pub type RebuildDone = Box<dyn FnOnce() + Send>;
/// A rebuild task spawner: receives the completion callback to invoke when done.
pub type RebuildCallback = dyn Fn(RebuildDone) + Send + Sync;
/// Called with the number of coalesced/coalesced-away events.
pub type CoalescedEventsCallback = dyn Fn(i32) + Send + Sync;

/// Java `AssetGeneratorReloadCoordinator.DelayedScheduler`.
pub trait DelayedScheduler: Send + Sync {
    /// Schedule `task` to run after `delay_millis`.
    fn schedule(&self, task: RebuildDone, delay_millis: u64);
}

/// Java `AssetGeneratorReloadCoordinator` — coalesces bursts of reload
/// events into one rebuild after the delay.
pub struct AssetGeneratorReloadCoordinator {
    delay_millis: u64,
    scheduler: Arc<dyn DelayedScheduler>,
    rebuild: Arc<RebuildCallback>,
    coalesced_events: Arc<CoalescedEventsCallback>,
    scheduled: Arc<AtomicBool>,
    pending_events: Arc<AtomicI32>,
}

impl AssetGeneratorReloadCoordinator {
    /// Java `AssetGeneratorReloadCoordinator(long delayMillis,
    /// DelayedScheduler scheduler, Supplier<? extends CompletionStage<?>> rebuild,
    /// IntConsumer coalescedEvents)`.
    ///
    /// The Rust rebuild callback receives a completion callback; it must
    /// invoke it when the rebuild finishes (synchronously or asynchronously).
    pub fn new(
        delay: Duration,
        scheduler: Arc<dyn DelayedScheduler>,
        rebuild: Arc<RebuildCallback>,
        coalesced_events: Arc<CoalescedEventsCallback>,
    ) -> Self {
        Self {
            delay_millis: delay.as_millis() as u64,
            scheduler,
            rebuild,
            coalesced_events,
            scheduled: Arc::new(AtomicBool::new(false)),
            pending_events: Arc::new(AtomicI32::new(0)),
        }
    }

    /// Java `void schedule()`.
    pub fn schedule(&self) {
        self.pending_events.fetch_add(1, Ordering::SeqCst);
        if !self.scheduled.swap(true, Ordering::SeqCst) {
            let scheduled = Arc::clone(&self.scheduled);
            let pending = Arc::clone(&self.pending_events);
            let rebuild = Arc::clone(&self.rebuild);
            let coalesced = Arc::clone(&self.coalesced_events);
            let scheduler = Arc::clone(&self.scheduler);
            let delay = self.delay_millis;
            // The drain loop owns its cloned state so the task is 'static.
            let task = Box::new(move || {
                drain(delay, scheduler, rebuild, coalesced, scheduled, pending);
            });
            self.scheduler.schedule(task, self.delay_millis);
        }
    }
}

fn drain(
    delay_millis: u64,
    scheduler: Arc<dyn DelayedScheduler>,
    rebuild: Arc<RebuildCallback>,
    coalesced_events: Arc<CoalescedEventsCallback>,
    scheduled: Arc<AtomicBool>,
    pending_events: Arc<AtomicI32>,
) {
    let event_count = pending_events.swap(0, Ordering::SeqCst);
    if event_count == 0 {
        finish(
            delay_millis,
            scheduler,
            rebuild,
            coalesced_events,
            scheduled,
            pending_events,
        );
        return;
    }
    if event_count > 1 {
        coalesced_events(event_count);
    }
    let completion = (
        delay_millis,
        Arc::clone(&scheduler),
        Arc::clone(&rebuild),
        Arc::clone(&coalesced_events),
        Arc::clone(&scheduled),
        Arc::clone(&pending_events),
    );
    let done = Box::new(move || {
        let (delay_millis, scheduler, rebuild, coalesced_events, scheduled, pending_events) =
            completion;
        finish(
            delay_millis,
            scheduler,
            rebuild,
            coalesced_events,
            scheduled,
            pending_events,
        );
    });
    // Java: catch RuntimeException, finish(), rethrow.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rebuild(done)));
    if let Err(payload) = result {
        finish(
            delay_millis,
            scheduler,
            rebuild,
            coalesced_events,
            scheduled,
            pending_events,
        );
        std::panic::resume_unwind(payload);
    }
}

fn finish(
    delay_millis: u64,
    scheduler: Arc<dyn DelayedScheduler>,
    rebuild: Arc<RebuildCallback>,
    coalesced_events: Arc<CoalescedEventsCallback>,
    scheduled: Arc<AtomicBool>,
    pending_events: Arc<AtomicI32>,
) {
    scheduled.store(false, Ordering::SeqCst);
    if pending_events.load(Ordering::SeqCst) > 0 && !scheduled.swap(true, Ordering::SeqCst) {
        let task_scheduler = Arc::clone(&scheduler);
        let task = Box::new(move || {
            drain(
                delay_millis,
                task_scheduler,
                rebuild,
                coalesced_events,
                scheduled,
                pending_events,
            );
        });
        scheduler.schedule(task, delay_millis);
    }
}

/// One unpublished candidate generator (Java `StagedWorldGenProvider.Candidate`).
pub struct PublishedBuild {
    /// The loaded generator.
    generator: Rc<ChunkGenerator>,
    /// Snapshot capture epoch.
    capture_epoch: u64,
}

impl PublishedBuild {
    /// Wrap a candidate generator with its capture epoch.
    pub fn new(generator: Rc<ChunkGenerator>, capture_epoch: u64) -> Self {
        Self {
            generator,
            capture_epoch,
        }
    }

    /// Java `Candidate.generator()`.
    pub fn generator(&self) -> Rc<ChunkGenerator> {
        Rc::clone(&self.generator)
    }

    /// Java `PublishedBuild.captureEpoch()`.
    pub fn capture_epoch(&self) -> u64 {
        self.capture_epoch
    }

    /// Shuts down the candidate generator.
    pub fn shutdown(&self) {
        self.generator.shutdown();
    }
}

/// Java `StagedWorldGenProvider.Installer`.
pub trait StagedInstaller {
    /// Installs the candidate generator.
    fn install(&self, generator: Rc<ChunkGenerator>) -> Result<(), String>;
}

impl<F> StagedInstaller for F
where
    F: Fn(Rc<ChunkGenerator>) -> Result<(), String>,
{
    fn install(&self, generator: Rc<ChunkGenerator>) -> Result<(), String> {
        self(generator)
    }
}

/// Java `StagedWorldGenProvider`.
pub trait StagedWorldGenProvider {
    /// The unpublished candidate type.
    type Candidate: Candidate;

    /// Builds an unpublished candidate (does not change the installed pair).
    fn build_candidate(&self) -> Result<Self::Candidate, WorldGenLoadError>;

    /// Attempts to install a candidate and takes responsibility for it.
    fn install_candidate(
        &self,
        candidate: Self::Candidate,
        installer: &dyn StagedInstaller,
    ) -> Result<bool, String>;
}

/// Java `StagedWorldGenProvider.Candidate`.
pub trait Candidate {
    /// Capture epoch of the asset snapshot used to build the candidate.
    fn capture_epoch(&self) -> u64;
    /// The candidate generator.
    fn generator(&self) -> Rc<ChunkGenerator>;
    /// Shuts down the candidate generator.
    fn shutdown(&self);
}

impl Candidate for PublishedBuild {
    fn capture_epoch(&self) -> u64 {
        self.capture_epoch
    }

    fn generator(&self) -> Rc<ChunkGenerator> {
        Rc::clone(&self.generator)
    }

    fn shutdown(&self) {
        self.generator.shutdown();
    }
}

/// Installs a candidate into a shared published slot with the Java
/// ownership/epoch rules: a stale candidate is shut down and rejected, an
/// installation failure shuts the candidate down and propagates the error,
/// and only a successful installation replaces the slot.
pub fn install_candidate(
    published: &Mutex<Option<PublishedBuild>>,
    candidate: PublishedBuild,
    installer: &dyn StagedInstaller,
) -> Result<bool, String> {
    {
        let guard = published
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(installed) = guard.as_ref() {
            if installed.capture_epoch() >= candidate.capture_epoch() {
                drop(guard);
                candidate.shutdown();
                return Ok(false);
            }
        }
    }
    if let Err(error) = installer.install(candidate.generator()) {
        candidate.shutdown();
        return Err(error);
    }
    *published
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(candidate);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    type ScheduledTask = (RebuildDone, u64);

    struct ImmediateScheduler {
        tasks: Mutex<Vec<ScheduledTask>>,
    }

    impl DelayedScheduler for ImmediateScheduler {
        fn schedule(&self, task: Box<dyn FnOnce() + Send>, delay_millis: u64) {
            self.tasks.lock().unwrap().push((task, delay_millis));
        }
    }

    fn dummy_generator() -> Rc<ChunkGenerator> {
        crate::chunk::chunk_generator::test_stubs::stub_generator()
    }

    #[test]
    fn install_rejects_stale_candidates_and_shuts_them_down() {
        let slot = Mutex::new(Some(PublishedBuild::new(dummy_generator(), 5)));
        let candidate = PublishedBuild::new(dummy_generator(), 5);
        let installed = Arc::new(AtomicUsize::new(0));
        let installer = {
            let installed = Arc::clone(&installed);
            move |_generator: Rc<ChunkGenerator>| {
                installed.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        };
        assert!(!install_candidate(&slot, candidate, &installer).expect("stale is not an error"));
        assert_eq!(installed.load(Ordering::SeqCst), 0);
        assert_eq!(slot.lock().unwrap().as_ref().unwrap().capture_epoch(), 5);
    }

    #[test]
    fn install_failure_rolls_back_and_keeps_previous_generator() {
        let previous = dummy_generator();
        let slot = Mutex::new(Some(PublishedBuild::new(Rc::clone(&previous), 1)));
        let candidate = PublishedBuild::new(dummy_generator(), 2);
        let fail = |_generator: Rc<ChunkGenerator>| Err("install failed".to_string());
        assert_eq!(
            install_candidate(&slot, candidate, &fail),
            Err("install failed".to_string())
        );
        let guard = slot.lock().unwrap();
        let installed = guard.as_ref().expect("previous remains");
        assert_eq!(installed.capture_epoch(), 1);
        assert!(Rc::ptr_eq(&installed.generator(), &previous));
    }

    #[test]
    fn coordinator_coalesces_events_and_finishes() {
        let scheduler = Arc::new(ImmediateScheduler {
            tasks: Mutex::new(Vec::new()),
        });
        let coalesced = Arc::new(AtomicUsize::new(0));
        let rebuilds = Arc::new(AtomicUsize::new(0));
        let coordinator = AssetGeneratorReloadCoordinator::new(
            Duration::from_millis(200),
            scheduler.clone(),
            {
                let rebuilds = Arc::clone(&rebuilds);
                Arc::new(move |done: Box<dyn FnOnce() + Send>| {
                    rebuilds.fetch_add(1, Ordering::SeqCst);
                    done();
                })
            },
            {
                let coalesced = Arc::clone(&coalesced);
                Arc::new(move |count: i32| {
                    coalesced.fetch_add(count as usize, Ordering::SeqCst);
                })
            },
        );
        coordinator.schedule();
        coordinator.schedule();
        coordinator.schedule();
        {
            let mut tasks = scheduler.tasks.lock().unwrap();
            let (task, delay) = tasks.remove(0);
            assert_eq!(delay, 200);
            drop(tasks);
            task();
        }
        assert_eq!(rebuilds.load(Ordering::SeqCst), 1);
        assert_eq!(coalesced.load(Ordering::SeqCst), 3);
    }
}
