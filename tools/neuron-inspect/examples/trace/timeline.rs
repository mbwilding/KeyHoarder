use std::ops::Range;

#[derive(Default)]
pub struct Timeline {
    first: usize,
    records: Vec<(u64, Vec<u8>)>,
}

impl Timeline {
    pub fn record(&mut self, index: usize, line: &[u8], name: &[u8]) {
        if self.records.is_empty() {
            self.first = index;
        }
        assert_eq!(index, self.first + self.records.len(), "trace gap");
        let pc = line.split(|&b| b == b'/').nth(1).expect("missing PC");
        let pc = u64::from_str_radix(std::str::from_utf8(pc).unwrap(), 16).expect("invalid PC");
        self.records.push((pc, name.to_vec()));
    }

    pub fn print(&self, case: usize, turn: usize, window: Option<Range<usize>>) {
        let mut rows = &self.records[..];
        if let Some(range) = window {
            rows = &rows[range.start - self.first..range.end - self.first];
        }
        assert!(!rows.is_empty());
        println!("case {case} turn {turn} total {}", rows.len());
        let mut offset = 0;
        for run in rows.chunk_by(|a, b| a.1 == b.1) {
            println!(
                "{offset:6} {:6} {:016x} {}",
                run.len(),
                run[0].0,
                String::from_utf8_lossy(&run[0].1)
            );
            offset += run.len();
        }
    }
}
