use web_time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Span {
    pub role: String,
    pub phase: &'static str,
    pub nanos: u128,
}

#[derive(Default)]
pub struct Recorder {
    pub role: String,
    pub spans: Vec<Span>,
}

impl Recorder {
    pub fn new(role: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            spans: Vec::new(),
        }
    }

    pub fn time<T>(&mut self, phase: &'static str, f: impl FnOnce() -> T) -> T {
        let t0 = Instant::now();
        let out = f();
        self.spans.push(Span {
            role: self.role.clone(),
            phase,
            nanos: t0.elapsed().as_nanos(),
        });
        out
    }

    pub fn total(&self) -> Duration {
        Duration::from_nanos(self.spans.iter().map(|s| s.nanos as u64).sum())
    }

    pub fn by_phase(&self, phase: &str) -> Duration {
        Duration::from_nanos(
            self.spans
                .iter()
                .filter(|s| s.phase == phase)
                .map(|s| s.nanos as u64)
                .sum(),
        )
    }

    pub fn phases(&self) -> Vec<&'static str> {
        let mut v: Vec<&'static str> = Vec::new();
        for s in &self.spans {
            if !v.contains(&s.phase) {
                v.push(s.phase);
            }
        }
        v
    }
}
