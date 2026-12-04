//! How far through a model job we are, as a share of the expected time (0–1000 ‰), so the summary
//! panel can show a moving bar for one-pass summaries and rewrites, not only for chunked ones.
//!
//! A job is a list of passes, each with the tokens the model will read and roughly how many it will
//! write. Reading and writing run at different speeds (measured on this computer), so each token is
//! weighted by its expected time. The bar never reaches 1000 before the job really ends, and never
//! goes backwards.

use crate::estimate::Speed;

/// Highest value shown before the job has finished.
const CAP: u32 = 990;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Pass {
    pub read: usize,
    pub write: usize,
}

pub(crate) struct Meter {
    read_tps: f64,
    write_tps: f64,
    passes: Vec<Pass>,
    total_secs: f64,
    last: u32,
}

impl Meter {
    pub fn new(speed: Speed, passes: Vec<Pass>) -> Self {
        let read_tps = speed.read_tps.max(0.1);
        let write_tps = speed.write_tps.max(0.1);
        let total_secs = passes.iter().map(|p| p.read as f64 / read_tps + p.write as f64 / write_tps).sum::<f64>().max(0.001);
        Self { read_tps, write_tps, passes, total_secs, last: 0 }
    }

    /// ‰ done while pass `index` has read `read` prompt tokens and written `written` tokens.
    /// Passes past the end (extra condensing rounds, a retry) hold the bar where it is.
    pub fn at(&mut self, index: usize, read: usize, written: usize) -> u32 {
        let secs = |p: &Pass, r: usize, w: usize| r.min(p.read) as f64 / self.read_tps + w.min(p.write) as f64 / self.write_tps;
        let before: f64 = self.passes.iter().take(index).map(|p| secs(p, p.read, p.write)).sum();
        let now = self.passes.get(index).map_or(0.0, |p| secs(p, read, written));
        let v = ((before + now) / self.total_secs * 1000.0).round() as u32;
        self.last = self.last.max(v.min(CAP));
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speed() -> Speed {
        Speed { read_tps: 50.0, write_tps: 10.0, chars_per_token: 4.0 }
    }

    #[test]
    fn one_pass_moves_through_reading_then_writing() {
        // 5000 read = 100 s, 1000 written = 100 s: halfway once reading is done.
        let mut m = Meter::new(speed(), vec![Pass { read: 5000, write: 1000 }]);
        assert_eq!(m.at(0, 0, 0), 0);
        assert_eq!(m.at(0, 2500, 0), 250);
        assert_eq!(m.at(0, 5000, 0), 500);
        assert_eq!(m.at(0, 5000, 500), 750);
        assert_eq!(m.at(0, 5000, 1000), CAP, "never shows done before it is");
    }

    #[test]
    fn never_goes_backwards_or_past_the_cap() {
        let mut m = Meter::new(speed(), vec![Pass { read: 100, write: 10 }, Pass { read: 100, write: 10 }]);
        let a = m.at(1, 50, 0);
        assert!(m.at(0, 10, 0) >= a, "an earlier position doesn't move the bar back");
        assert_eq!(m.at(1, 1000, 5000), CAP, "more than expected is held at the cap");
        assert_eq!(m.at(7, 0, 0), CAP, "passes past the plan hold");
    }

    #[test]
    fn chunked_jobs_count_each_pass() {
        let p = Pass { read: 500, write: 100 }; // 10 s + 10 s each
        let mut m = Meter::new(speed(), vec![p, p, p, p]);
        assert_eq!(m.at(1, 0, 0), 250);
        assert_eq!(m.at(3, 500, 0), 875);
    }

    #[test]
    fn nonsense_speeds_dont_divide_by_zero() {
        let mut m = Meter::new(Speed { read_tps: 0.0, write_tps: 0.0, chars_per_token: 4.0 }, vec![]);
        assert_eq!(m.at(0, 10, 10), 0);
    }
}
