//! Per-connection application admission. Transport congestion control stays active.
use crate::admission::Lane;
use std::{
    collections::{HashMap, VecDeque},
    time::Duration,
};

const ROTATION: [usize; 7] = [0, 1, 0, 2, 0, 1, 0];
struct Pending<T> {
    channel: u32,
    bytes: usize,
    item: T,
}
pub struct Dispatch<T> {
    pub ticket: u64,
    pub channel: u32,
    pub item: T,
}
pub struct Scheduler<T> {
    queues: [VecDeque<Pending<T>>; 3],
    active: HashMap<u64, (u32, usize)>,
    next: u64,
    cursor: usize,
    window: usize,
    max: usize,
    successes: usize,
    used: usize,
    capacity: usize,
    target: Duration,
}
impl<T> Scheduler<T> {
    pub fn new(max: usize, capacity: usize, target: Duration) -> Option<Self> {
        if !(1..=1024).contains(&max) || capacity == 0 || target.is_zero() {
            return None;
        }
        Some(Self {
            queues: Default::default(),
            active: HashMap::new(),
            next: 0,
            cursor: 0,
            window: max,
            max,
            successes: 0,
            used: 0,
            capacity,
            target,
        })
    }
    pub fn window(&self) -> usize {
        self.window
    }
    pub fn reserved(&self) -> usize {
        self.used
    }
    /// Caller supplies the retained cost including the payload. Return the job on overload.
    pub fn submit(&mut self, lane: Lane, channel: u32, bytes: usize, item: T) -> Result<(), T> {
        if channel == 0
            || bytes == 0
            || bytes > self.capacity - self.used
            || self.queues.iter().map(VecDeque::len).sum::<usize>() >= 4096
        {
            return Err(item);
        }
        let index = match lane {
            Lane::Control => 0,
            Lane::Tokens => 1,
            Lane::Bulk => 2,
        };
        // A channel has one priority until its backlog drains.
        if self
            .queues
            .iter()
            .enumerate()
            .any(|(i, q)| i != index && q.iter().any(|p| p.channel == channel))
        {
            return Err(item);
        }
        self.used += bytes;
        self.queues[index].push_back(Pending {
            channel,
            bytes,
            item,
        });
        Ok(())
    }
    pub fn dispatch(&mut self) -> Option<Dispatch<T>> {
        if self.active.len() >= self.window {
            return None;
        }
        for _ in 0..ROTATION.len() {
            let i = ROTATION[self.cursor];
            self.cursor = (self.cursor + 1) % ROTATION.len();
            let q = &mut self.queues[i];
            if let Some(pos) = q
                .iter()
                .position(|p| !self.active.values().any(|(ch, _)| *ch == p.channel))
            {
                self.next = self.next.checked_add(1)?;
                let job = q.remove(pos)?;
                self.active.insert(self.next, (job.channel, job.bytes));
                return Some(Dispatch {
                    ticket: self.next,
                    channel: job.channel,
                    item: job.item,
                });
            }
        }
        None
    }
    /// None indicates failure, timeout or cancellation. Duplicate completions have no effect.
    pub fn finish(&mut self, ticket: u64, rtt: Option<Duration>) -> bool {
        let Some((_, bytes)) = self.active.remove(&ticket) else {
            return false;
        };
        self.used -= bytes;
        if rtt.is_none_or(|d| d > self.target) {
            self.window = (self.window / 2).max(1);
            self.successes = 0
        } else if self.window < self.max {
            self.successes += 1;
            if self.successes >= self.window {
                self.window += 1;
                self.successes = 0
            }
        }
        true
    }
}
#[test]
fn bounded_fair_and_adaptive() {
    let fast = Duration::from_millis(1);
    let mut s = Scheduler::new(4, 21, fast).unwrap();
    for i in 0..7 {
        for (channel, lane) in [(1, Lane::Control), (2, Lane::Tokens), (3, Lane::Bulk)] {
            s.submit(lane, channel, 1, i).unwrap()
        }
    }
    assert!(s.submit(Lane::Bulk, 4, 1, 0).is_err());
    let mut order = vec![];
    for _ in 0..7 {
        let job = s.dispatch().unwrap();
        order.push(job.channel);
        assert!(s.finish(job.ticket, Some(fast)))
    }
    assert_eq!(order, [1, 2, 1, 3, 1, 2, 1]);
    let a = s.dispatch().unwrap();
    let b = s.dispatch().unwrap();
    let c = s.dispatch().unwrap();
    assert_ne!(a.channel, b.channel);
    assert!(s.dispatch().is_none());
    assert!(s.finish(b.ticket, None));
    assert!(!s.finish(b.ticket, None));
    assert_eq!(s.window(), 2);
    assert!(s.dispatch().is_none());
    assert!(s.finish(a.ticket, Some(fast * 2)));
    assert_eq!(s.window(), 1);
    s.finish(c.ticket, Some(fast));
    while let Some(job) = s.dispatch() {
        s.finish(job.ticket, Some(fast));
    }
    assert_eq!((s.window(), s.reserved()), (4, 0));
}

#[test]
fn blocked_channel_does_not_block_another_channel() {
    let mut s = Scheduler::new(2, 16, Duration::from_millis(2)).unwrap();
    assert!(s.submit(Lane::Control, 0, 1, 0).is_err());
    assert!(s.submit(Lane::Tokens, 1, 0, 0).is_err());
    s.submit(Lane::Tokens, 1, 8, 1).unwrap();
    s.submit(Lane::Tokens, 1, 4, 2).unwrap();
    assert!(s.submit(Lane::Control, 1, 1, 3).is_err());
    s.submit(Lane::Tokens, 2, 4, 4).unwrap();
    let first = s.dispatch().unwrap();
    assert_eq!(first.item, 1);
    assert_eq!(s.dispatch().unwrap().item, 4);
    assert!(s.dispatch().is_none());
    assert!(s.submit(Lane::Bulk, 3, 1, 5).is_err());
    assert!(s.finish(first.ticket, Some(Duration::from_millis(1))));
    assert_eq!(s.dispatch().unwrap().item, 2);
}
