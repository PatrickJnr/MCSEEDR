use super::*;

enum Step<P, D> {
    Progress(P),
    Done(Result<D, String>),
}

pub(super) struct Job<P, D> {
    steps: Option<mpsc::Receiver<Step<P, D>>>,
    pub(super) progress: Option<P>,
}

impl<P, D> Default for Job<P, D> {
    fn default() -> Self {
        Self {
            steps: None,
            progress: None,
        }
    }
}

impl<P: Send + 'static, D: Send + 'static> Job<P, D> {
    pub(super) fn run(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce(&dyn Fn(P)) -> Result<D, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.steps = Some(rx);
        self.progress = None;
        let ctx = ctx.clone();
        thread::spawn(move || {
            let send = |step| {
                if tx.send(step).is_ok() {
                    ctx.request_repaint();
                }
            };
            let result = work(&|progress| send(Step::Progress(progress)));
            send(Step::Done(result));
        });
    }

    pub(super) fn callback(
        &mut self,
        ctx: &egui::Context,
    ) -> impl FnOnce(Result<D, String>) + Send + 'static {
        let (tx, rx) = mpsc::channel();
        self.steps = Some(rx);
        self.progress = None;
        let ctx = ctx.clone();
        move |result| {
            if tx.send(Step::Done(result)).is_ok() {
                ctx.request_repaint();
            }
        }
    }

    pub(super) fn poll(&mut self) -> Option<Result<D, String>> {
        let result = loop {
            match self.steps.as_ref()?.try_recv() {
                Ok(Step::Progress(progress)) => self.progress = Some(progress),
                Ok(Step::Done(result)) => break result,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    break Err("The task stopped unexpectedly.".to_string());
                }
            }
        };
        self.stop();
        Some(result)
    }
}

impl<P, D> Job<P, D> {
    pub(super) fn busy(&self) -> bool {
        self.steps.is_some()
    }

    pub(super) fn wait(&mut self, longest: Duration) {
        if let Some(steps) = self.steps.take() {
            let _ = steps.recv_timeout(longest);
        }
    }

    pub(super) fn stop(&mut self) {
        self.steps = None;
        self.progress = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait<P: Send + 'static, D: Send + 'static>(job: &mut Job<P, D>) -> Result<D, String> {
        loop {
            if let Some(result) = job.poll() {
                return result;
            }
            thread::yield_now();
        }
    }

    #[test]
    fn jobs_report_progress_results_and_crashes() {
        let ctx = egui::Context::default();
        let mut job: Job<u32, u32> = Job::default();
        assert!(job.poll().is_none());
        job.run(&ctx, |report| {
            report(7);
            Ok(42)
        });
        assert!(job.busy());
        assert_eq!(wait(&mut job), Ok(42));
        assert!(!job.busy());
        job.run(&ctx, |_| panic!("crash on purpose"));
        assert!(wait(&mut job).is_err());
        let done = job.callback(&ctx);
        done(Err("no".to_string()));
        assert_eq!(wait(&mut job), Err("no".to_string()));
    }
}
