use rustc_hash::FxHashSet;
use std::fmt::Debug;
use std::hash::Hash;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread::JoinHandle;
use std::time::Instant;

pub trait Work: Send + Sync + 'static {
    type Job: Copy + Debug + Eq + Hash + Send + 'static;
    type Task: Send + 'static;
    type Done: Send + 'static;

    fn job(task: &Self::Task) -> Self::Job;
    fn run(&self, task: Self::Task) -> Result<Self::Done, String>;
}

pub struct Report<W: Work> {
    pub job: W::Job,
    pub millis: f32,
    pub done: Result<W::Done, String>,
    epoch: u64,
}

struct Queue<W: Work> {
    work: Option<Arc<W>>,
    epoch: u64,
    waiting: Vec<W::Task>,
    running: FxHashSet<W::Job>,
    closing: bool,
}

struct Shared<W: Work> {
    queue: Mutex<Queue<W>>,
    wake: Condvar,
}

impl<W: Work> Shared<W> {
    fn lock(&self) -> MutexGuard<'_, Queue<W>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn next(&self) -> Option<(Arc<W>, u64, W::Task)> {
        let mut queue = self.lock();
        loop {
            if queue.closing {
                return None;
            }
            if let Some(work) = queue.work.clone()
                && let Some(task) = queue.waiting.pop()
            {
                queue.running.insert(W::job(&task));
                return Some((work, queue.epoch, task));
            }
            queue = self
                .wake
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

#[cfg(windows)]
fn yield_to_the_window() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> isize;
        fn SetThreadPriority(thread: isize, priority: i32) -> i32;
    }
    const BELOW_NORMAL: i32 = -1;
    unsafe {
        SetThreadPriority(GetCurrentThread(), BELOW_NORMAL);
    }
}

#[cfg(not(windows))]
fn yield_to_the_window() {}

pub struct Pool<W: Work> {
    shared: Arc<Shared<W>>,
    workers: Vec<JoinHandle<()>>,
    results: mpsc::Receiver<Report<W>>,
}

impl<W: Work> Pool<W> {
    pub fn new(
        name: &str,
        threads: usize,
        wake_window: impl Fn() + Clone + Send + 'static,
    ) -> Self {
        let shared: Arc<Shared<W>> = Arc::new(Shared {
            queue: Mutex::new(Queue {
                work: None,
                epoch: 0,
                waiting: Vec::new(),
                running: FxHashSet::default(),
                closing: false,
            }),
            wake: Condvar::new(),
        });
        let (sender, results) = mpsc::channel();
        let start = |index: usize| {
            let (shared, sender) = (Arc::clone(&shared), sender.clone());
            let wake_window = wake_window.clone();
            let work = move || {
                yield_to_the_window();
                while let Some((work, epoch, task)) = shared.next() {
                    let started = Instant::now();
                    let job = W::job(&task);
                    let done = catch_unwind(AssertUnwindSafe(|| work.run(task)))
                        .unwrap_or_else(|_| Err(format!("the world generator failed at {job:?}")));
                    let report = Report {
                        job,
                        millis: started.elapsed().as_secs_f32() * 1000.0,
                        done,
                        epoch,
                    };
                    if sender.send(report).is_err() {
                        break;
                    }
                    wake_window();
                }
            };
            std::thread::Builder::new()
                .name(format!("mcseedr-{name}-{index}"))
                .spawn(work)
                .ok()
        };
        let workers = (0..threads.max(1)).filter_map(start).collect();
        Self {
            shared,
            workers,
            results,
        }
    }

    pub fn size(&self) -> usize {
        self.workers.len()
    }

    pub fn begin(&self, work: Option<Arc<W>>) {
        let mut queue = self.shared.lock();
        queue.work = work;
        queue.epoch += 1;
        queue.waiting.clear();
        queue.running.clear();
    }

    pub fn collect(&self) -> Vec<Report<W>> {
        let mut reports: Vec<Report<W>> = self.results.try_iter().collect();
        if !reports.is_empty() {
            let mut queue = self.shared.lock();
            reports.retain(|report| report.epoch == queue.epoch);
            for report in &reports {
                queue.running.remove(&report.job);
            }
        }
        reports
    }

    pub fn assign(&self, mut last_first: Vec<W::Task>) -> usize {
        let mut queue = self.shared.lock();
        last_first.retain(|task| !queue.running.contains(&W::job(task)));
        let open = last_first.len() + queue.running.len();
        queue.waiting = last_first;
        drop(queue);
        self.shared.wake.notify_all();
        open
    }
}

impl<W: Work> Drop for Pool<W> {
    fn drop(&mut self) {
        self.shared.lock().closing = true;
        self.shared.wake.notify_all();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct Squares;

    impl Work for Squares {
        type Job = u32;
        type Task = u32;
        type Done = u32;

        fn job(task: &u32) -> u32 {
            *task
        }

        fn run(&self, task: u32) -> Result<u32, String> {
            assert!(task != 13, "unlucky");
            Ok(task * task)
        }
    }

    fn wait(pool: &Pool<Squares>, count: usize) -> Vec<Report<Squares>> {
        let started = Instant::now();
        let mut reports = Vec::new();
        while reports.len() < count && started.elapsed() < Duration::from_secs(10) {
            reports.extend(pool.collect());
            std::thread::sleep(Duration::from_millis(1));
        }
        reports
    }

    #[test]
    fn a_pool_survives_failures_and_forgets_the_old_world() {
        let pool = Pool::new("test", 3, || {});
        pool.begin(Some(Arc::new(Squares)));
        assert_eq!(pool.assign(vec![2, 13, 5]), 3);
        let mut reports = wait(&pool, 3);
        reports.sort_by_key(|report| report.job);
        assert_eq!(reports[0].done, Ok(4));
        assert_eq!(reports[1].done, Ok(25));
        assert!(reports[2].done.is_err());

        pool.assign((0..64).collect());
        pool.begin(Some(Arc::new(Squares)));
        pool.assign(vec![100]);
        let reports = wait(&pool, 1);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].job, 100);
    }
}
