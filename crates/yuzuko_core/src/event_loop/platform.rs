//! V8 platform that delivers foreground tasks to the runtime event loop.

use std::any::Any;
use std::collections::HashSet;
use std::collections::{HashMap, VecDeque};
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

use v8::PlatformImpl;

struct ReadyQueue {
  tasks: VecDeque<v8::Task>,
  /// Set by [`TaskQueue::poke`] under this mutex so a waiter cannot miss it.
  poked: bool,
}

/// A V8 foreground task that runs at `when`.
struct Delayed {
  when: Instant,
  task: v8::Task,
  /// Whether the realm stays alive until the task runs.
  ///
  /// V8 posts its heap housekeeping (the memory reducer, the memory
  /// balancer, metrics) as nestable delayed tasks that post the next one when
  /// they run, so waiting for them would keep a finished script alive for
  /// good. Non-nestable delayed tasks finish: an `Atomics.waitAsync` timeout
  /// and incremental sweeping. Only those keep the realm alive.
  keep_alive: bool,
}

/// Queue of V8 foreground tasks. Posts from any thread wake the event loop.
pub struct TaskQueue {
  ready: Mutex<ReadyQueue>,
  delayed: Mutex<Vec<Delayed>>,
  cvar: Condvar,
  #[cfg(test)]
  waits: AtomicUsize,
  /// Wakes a host event loop that is blocked outside this condvar.
  waker: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
  /// Wakes a thread blocked in `poll` or `WaitForMultipleObjects`, which the
  /// host waker above does not interrupt. The REPL editor installs this.
  io_waker: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
  /// Results from background work, drained on the main thread.
  ///
  /// `urgent` runs before `ready`. A starved audio refill uses it so a
  /// decoder continuation cannot empty the output ring. A due animation
  /// frame still runs first: the event loop checks that before either queue.
  jobs: Mutex<PendingJobs>,
}

struct PendingJobs {
  running: HashSet<u64>,
  /// Running jobs that do not keep the event loop alive.
  unreferenced: HashSet<u64>,
  urgent: VecDeque<(u64, Box<dyn Any + Send>)>,
  ready: VecDeque<(u64, Box<dyn Any + Send>)>,
}

impl TaskQueue {
  pub fn new() -> Arc<Self> {
    Arc::new(Self {
      ready: Mutex::new(ReadyQueue {
        tasks: VecDeque::new(),
        poked: false,
      }),
      delayed: Mutex::new(Vec::new()),
      cvar: Condvar::new(),
      #[cfg(test)]
      waits: AtomicUsize::new(0),
      waker: Mutex::new(None),
      io_waker: Mutex::new(None),
      jobs: Mutex::new(PendingJobs {
        running: HashSet::new(),
        unreferenced: HashSet::new(),
        urgent: VecDeque::new(),
        ready: VecDeque::new(),
      }),
    })
  }

  pub fn job_started(&self, id: u64) {
    let mut jobs = self.jobs.lock().expect("job queue");
    jobs.running.insert(id);
  }

  /// Forgets a job that is waiting for a result that may never come.
  #[cfg(feature = "ffi")]
  pub(crate) fn job_stopped(&self, id: u64) {
    let mut jobs = self.jobs.lock().expect("job queue");
    jobs.running.remove(&id);
    jobs.unreferenced.remove(&id);
  }

  /// Whether the job `id` keeps the event loop alive. A finished job is left
  /// alone.
  pub(crate) fn set_job_referenced(&self, id: u64, referenced: bool) {
    let mut jobs = self.jobs.lock().expect("job queue");
    if referenced {
      jobs.unreferenced.remove(&id);
    } else if jobs.running.contains(&id) {
      jobs.unreferenced.insert(id);
    }
  }

  /// Queues `value` for the main thread and wakes the event loop.
  ///
  /// The ready-queue lock is held across the notify so a waiter cannot miss
  /// the wake between its emptiness check and `wait`.
  pub fn job_finished(&self, id: u64, value: Box<dyn Any + Send>) {
    self.finish_job(id, value, false);
  }

  /// Like [`Self::job_finished`], and the callback runs before a normal job.
  pub(crate) fn job_finished_urgent(
    &self,
    id: u64,
    value: Box<dyn Any + Send>,
  ) {
    self.finish_job(id, value, true);
  }

  fn finish_job(&self, id: u64, value: Box<dyn Any + Send>, urgent: bool) {
    {
      let _ready = self.ready.lock().expect("task queue");
      let mut jobs = self.jobs.lock().expect("job queue");
      if urgent {
        jobs.urgent.push_back((id, value));
      } else {
        jobs.ready.push_back((id, value));
      }
      jobs.running.remove(&id);
      jobs.unreferenced.remove(&id);
      self.cvar.notify_one();
    }
    self.wake_host();
  }

  pub fn pop_job(&self) -> Option<(u64, Box<dyn Any + Send>)> {
    let mut jobs = self.jobs.lock().expect("job queue");
    jobs.urgent.pop_front().or_else(|| jobs.ready.pop_front())
  }

  /// A completed job is waiting to run.
  pub fn jobs_ready(&self) -> bool {
    let jobs = self.jobs.lock().expect("job queue");
    !jobs.urgent.is_empty() || !jobs.ready.is_empty()
  }

  pub fn jobs_pending(&self) -> bool {
    let jobs = self.jobs.lock().expect("job queue");
    jobs.running.len() > jobs.unreferenced.len()
      || !jobs.urgent.is_empty()
      || !jobs.ready.is_empty()
  }

  pub fn set_waker(&self, waker: Option<Arc<dyn Fn() + Send + Sync>>) {
    *self.waker.lock().expect("task waker") = waker;
  }

  pub(crate) fn set_io_waker(
    &self,
    waker: Option<Arc<dyn Fn() + Send + Sync>>,
  ) {
    *self.io_waker.lock().expect("io waker") = waker;
  }

  fn notify(&self) {
    self.cvar.notify_one();
    self.wake_host();
  }

  fn wake_host(&self) {
    let waker = self.waker.lock().expect("task waker").clone();
    let io = self.io_waker.lock().expect("io waker").clone();
    if let Some(waker) = waker {
      waker();
    }
    if let Some(io) = io {
      io();
    }
  }

  /// A background job has finished and its callback has not run yet.
  ///
  /// An in-flight listen does not count: playback stays quiet until the
  /// device asks for more audio.
  pub(crate) fn job_ready(&self) -> bool {
    let jobs = self.jobs.lock().expect("job queue");
    !jobs.urgent.is_empty() || !jobs.ready.is_empty()
  }

  pub fn push(&self, task: v8::Task) {
    self.ready.lock().expect("task queue").tasks.push_back(task);
    self.notify();
  }

  /// Wakes a waiter that is blocked in [`Self::wait`] without posting a task.
  ///
  /// The flag is stored under the same mutex as the wait condition. A poke
  /// that arrives before `wait` must still be observed, or a worker message
  /// sits unread until the caller's deadline.
  pub fn poke(&self) {
    {
      let mut ready = self.ready.lock().expect("task queue");
      ready.poked = true;
      self.cvar.notify_one();
    }
    self.wake_host();
  }

  /// Returns whether [`Self::poke`] ran since the previous poll, and clears it.
  pub fn poll_poke(&self) -> bool {
    let mut ready = self.ready.lock().expect("task queue");
    let poked = ready.poked;
    ready.poked = false;
    poked
  }

  pub fn push_delayed(
    &self,
    task: v8::Task,
    delay_secs: f64,
    keep_alive: bool,
  ) {
    let when = Instant::now() + Duration::from_secs_f64(delay_secs.max(0.0));
    self
      .delayed
      .lock()
      .expect("delayed task queue")
      .push(Delayed {
        when,
        task,
        keep_alive,
      });
    self.notify();
  }

  /// Drops posted V8 tasks. Nestable heap housekeeping stays on this queue
  /// after an isolate is disposed, and running it on the next isolate is
  /// undefined.
  pub fn discard_v8_tasks(&self) {
    self.ready.lock().expect("task queue").tasks.clear();
    self.delayed.lock().expect("delayed task queue").clear();
  }

  pub fn pop_ready(&self) -> Option<v8::Task> {
    if let Some(task) = self.ready.lock().expect("task queue").tasks.pop_front()
    {
      return Some(task);
    }
    let mut delayed = self.delayed.lock().expect("delayed task queue");
    let now = Instant::now();
    let pos = delayed
      .iter()
      .enumerate()
      .filter(|(_, item)| item.when <= now)
      .min_by_key(|(_, item)| item.when)
      .map(|(index, _)| index)?;
    Some(delayed.swap_remove(pos).task)
  }

  #[cfg(test)]
  /// Times the event loop blocked in [`Self::wait`] waiting for a task.
  pub fn wait_count(&self) -> usize {
    self.waits.load(Ordering::SeqCst)
  }

  /// Delayed tasks that keep the realm alive. Heap housekeeping is not a
  /// timer a test left behind.
  pub fn pending_delayed(&self) -> usize {
    self
      .delayed
      .lock()
      .expect("delayed task queue")
      .iter()
      .filter(|item| item.keep_alive)
      .count()
  }

  pub fn next_wait(&self) -> Option<Duration> {
    if !self.ready.lock().expect("task queue").tasks.is_empty() {
      return Some(Duration::ZERO);
    }
    let delayed = self.delayed.lock().expect("delayed task queue");
    delayed
      .iter()
      .map(|item| item.when.saturating_duration_since(Instant::now()))
      .min()
  }

  /// Whether no task is ready and no delayed task keeps the realm alive.
  ///
  /// Housekeeping tasks (see [`Delayed::keep_alive`]) still run on time
  /// while something else keeps the realm alive, because
  /// [`Self::next_wait`] includes them.
  pub fn is_idle(&self) -> bool {
    self.ready.lock().expect("task queue").tasks.is_empty()
      && !self
        .delayed
        .lock()
        .expect("delayed task queue")
        .iter()
        .any(|item| item.keep_alive)
  }

  pub fn wait(&self, timeout: Option<Duration>) {
    // `wait_timeout` on macOS often wakes several milliseconds late. A 1 ms
    // timer then misses the web-platform test that expects a sub-4 ms delay.
    if let Some(timeout) = timeout
      && timeout <= Duration::from_millis(5)
    {
      let start = Instant::now();
      while start.elapsed() < timeout {
        let mut ready = self.ready.lock().expect("task queue");
        if !ready.tasks.is_empty() || ready.poked || self.job_ready() {
          ready.poked = false;
          return;
        }
        drop(ready);
        // Yielding here gives the scheduler a chance to delay a 1 ms timer
        // past the 4 ms web-platform bound. Stay on the core instead.
        std::hint::spin_loop();
      }
      return;
    }
    let mut ready = self.ready.lock().expect("task queue");
    if !ready.tasks.is_empty() || ready.poked || self.job_ready() {
      ready.poked = false;
      return;
    }
    #[cfg(test)]
    self.waits.fetch_add(1, Ordering::SeqCst);
    let mut ready = match timeout {
      Some(duration) => {
        self
          .cvar
          .wait_timeout(ready, duration)
          .expect("task queue wait")
          .0
      }
      None => self.cvar.wait(ready).expect("task queue wait"),
    };
    ready.poked = false;
  }
}

pub struct HostPlatform {
  pub queue: Arc<TaskQueue>,
}

static ISOLATE_QUEUES: LazyLock<Mutex<HashMap<usize, Arc<TaskQueue>>>> =
  LazyLock::new(|| Mutex::new(HashMap::new()));

/// Routes V8 foreground tasks for `isolate` onto `queue`.
///
/// `token` is [`isolate_token`]. The main isolate stays on the platform
/// queue, so it does not need a binding.
pub fn bind_isolate(token: usize, queue: Arc<TaskQueue>) {
  ISOLATE_QUEUES
    .lock()
    .expect("isolate queues")
    .insert(token, queue);
}

/// Call it after the isolate is disposed. Disposal posts tasks, and a task
/// that fell through to the platform queue would run on the main thread
/// against a heap this thread is still tearing down.
///
/// Another thread may already have bound a new isolate at the same address, so
/// only the binding to `queue` is removed.
pub fn unbind_isolate(token: usize, queue: &Arc<TaskQueue>) {
  let mut queues = ISOLATE_QUEUES.lock().expect("isolate queues");
  if queues
    .get(&token)
    .is_some_and(|bound| Arc::ptr_eq(bound, queue))
  {
    queues.remove(&token);
  }
}

/// Address of the V8 isolate. `post_task` receives the same pointer.
pub fn isolate_token(isolate: &v8::Isolate) -> usize {
  let raw = unsafe { isolate.as_raw_isolate_ptr() };
  assert_eq!(
    std::mem::size_of::<v8::UnsafeRawIsolatePtr>(),
    std::mem::size_of::<usize>()
  );
  unsafe { std::mem::transmute_copy(&raw) }
}

impl HostPlatform {
  fn queue_for(&self, isolate: *mut std::ffi::c_void) -> Arc<TaskQueue> {
    if !isolate.is_null()
      && let Some(queue) = ISOLATE_QUEUES
        .lock()
        .expect("isolate queues")
        .get(&(isolate as usize))
    {
      return Arc::clone(queue);
    }
    Arc::clone(&self.queue)
  }
}

impl PlatformImpl for HostPlatform {
  fn post_task(&self, isolate: *mut std::ffi::c_void, task: v8::Task) {
    self.queue_for(isolate).push(task);
  }

  fn post_non_nestable_task(
    &self,
    isolate: *mut std::ffi::c_void,
    task: v8::Task,
  ) {
    self.post_task(isolate, task);
  }

  fn post_delayed_task(
    &self,
    isolate: *mut std::ffi::c_void,
    task: v8::Task,
    delay_secs: f64,
  ) {
    self
      .queue_for(isolate)
      .push_delayed(task, delay_secs, false);
  }

  fn post_non_nestable_delayed_task(
    &self,
    isolate: *mut std::ffi::c_void,
    task: v8::Task,
    delay_secs: f64,
  ) {
    self.queue_for(isolate).push_delayed(task, delay_secs, true);
  }
}

#[cfg(test)]
mod tests {
  use std::time::{Duration, Instant};

  use super::TaskQueue;

  #[test]
  fn poke_before_wait_returns() {
    let queue = TaskQueue::new();
    queue.poke();
    let started = Instant::now();
    queue.wait(Some(Duration::from_secs(2)));
    assert!(started.elapsed() < Duration::from_millis(200));
  }
}
