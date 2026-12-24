//! Partitioned exact sums over Arrow batches. Runs are private to a single call.
//! The caller owns decoding and the output consumer. This layer retains one
//! partition, at most 64 sorted files and a fixed set of merge buffers.
use arrow_array::{Int64Array, RecordBatch};
use prpl_diag::error_text;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, Write};
use std::path::Path;

/// Limits for a single grouping operation. Spill bytes include merge writes.
#[derive(Clone, Copy)]
pub struct Limits<'a> {
    /// Maximum source rows resident in the sorting buffer.
    pub partition_rows: usize,
    /// Maximum cumulative external bytes. Zero denies every spill.
    pub spill_bytes: u64,
    /// Location for temporary runs, opened only if required.
    pub directory: &'a Path,
}

/// Measured logical work, excluding input and output buffers.
#[derive(Clone, Copy, Debug, Default)]
pub struct Report {
    /// Number of source rows consumed.
    pub rows: u64,
    /// Largest source partition.
    pub peak_rows: usize,
    /// Count of original disk partitions, excluding intermediate merges.
    pub partitions: u64,
    /// Total serialized bytes, including intermediate and final runs.
    pub spill_bytes: u64,
}

/// One sorted group. A null value contributes one row and no sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Group {
    /// Missing keys form a single group before all numeric keys.
    pub key: Option<i64>,
    /// Total rows, including missing values.
    pub rows: u64,
    /// Count of valid samples.
    pub present: u64,
    /// Sum of all valid values, zero for an empty group.
    pub sum: i128,
}

const BYTES: usize = 41;
impl Group {
    fn new(key: Option<i64>, value: Option<i64>) -> Self {
        Self {
            key,
            rows: 1,
            present: u64::from(value.is_some()),
            sum: i128::from(value.unwrap_or_default()),
        }
    }

    fn add(&mut self, other: Self) {
        // Disjoint subsets of at most u64::MAX signed i64 samples always fit i128.
        self.rows += other.rows;
        self.present += other.present;
        self.sum += other.sum;
    }

    fn encode(self) -> [u8; BYTES] {
        let mut bytes = [0; BYTES];
        bytes[0] = u8::from(self.key.is_some());
        bytes[1..9].copy_from_slice(&self.key.unwrap_or_default().to_le_bytes());
        bytes[9..17].copy_from_slice(&self.rows.to_le_bytes());
        bytes[17..25].copy_from_slice(&self.present.to_le_bytes());
        bytes[25..].copy_from_slice(&self.sum.to_le_bytes());
        bytes
    }

    fn decode(bytes: [u8; BYTES]) -> Self {
        let key = i64::from_le_bytes(bytes[1..9].try_into().expect("eight bytes"));
        Self {
            key: (bytes[0] != 0).then_some(key),
            rows: u64::from_le_bytes(bytes[9..17].try_into().expect("eight bytes")),
            present: u64::from_le_bytes(bytes[17..25].try_into().expect("eight bytes")),
            sum: i128::from_le_bytes(bytes[25..].try_into().expect("sixteen bytes")),
        }
    }
}

fn io_error(error: &std::io::Error) -> String {
    format!(error_text!(group_spill_io), error)
}

struct Run {
    file: File,
    count: u64,
}
struct Reader {
    file: BufReader<File>,
    remaining: u64,
}

impl Run {
    fn reader(self) -> Reader {
        Reader {
            file: BufReader::new(self.file),
            remaining: self.count,
        }
    }
}
impl Reader {
    fn read(&mut self) -> Result<Option<Group>, String> {
        if self.remaining == 0 {
            return Ok(None);
        }
        let mut buf = [0; BYTES];
        self.file.read_exact(&mut buf).map_err(|e| io_error(&e))?;
        self.remaining -= 1;
        Ok(Some(Group::decode(buf)))
    }
}

struct Writer {
    file: BufWriter<File>,
    count: u64,
}
impl Writer {
    fn open(path: &Path) -> Result<Self, String> {
        let file = tempfile::tempfile_in(path).map_err(|e| io_error(&e))?;
        Ok(Self {
            file: BufWriter::new(file),
            count: 0,
        })
    }
    fn finish(self) -> Result<Run, String> {
        let mut file = self.file.into_inner().map_err(|e| io_error(e.error()))?;
        file.rewind().map_err(|e| io_error(&e))?;
        Ok(Run {
            file,
            count: self.count,
        })
    }
}

/// Completed reduction, including a streaming reader of the final groups.
pub struct Groups {
    /// Work measured before exposing any output.
    pub report: Report,
    data: Source,
}
enum Source {
    Memory(std::vec::IntoIter<Group>),
    Disk(Reader),
}

impl Iterator for Groups {
    type Item = Result<Group, String>;
    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.data {
            Source::Memory(rows) => rows.next().map(Ok),
            Source::Disk(reader) => match reader.read() {
                Ok(next) => next.map(Ok),
                Err(err) => {
                    reader.remaining = 0;
                    Some(Err(err))
                }
            },
        }
    }
}

struct Job<'a> {
    limits: Limits<'a>,
    report: Report,
    cancelled: &'a mut dyn FnMut(Report) -> bool,
}

impl Job<'_> {
    fn check(&mut self) -> Result<(), String> {
        if (self.cancelled)(self.report) {
            return Err(format!(
                error_text!(group_cancelled),
                self.report.rows, self.report.spill_bytes
            ));
        }
        Ok(())
    }
    fn cost(&self) -> Result<u64, String> {
        let next = u128::from(self.report.spill_bytes) + BYTES as u128;
        if next > u128::from(self.limits.spill_bytes) {
            return Err(format!(
                error_text!(group_spill_limit),
                next, self.limits.spill_bytes
            ));
        }
        Ok(u64::try_from(next).expect("within u64 limit"))
    }
    fn write(&mut self, out: &mut Writer, group: Group) -> Result<(), String> {
        self.check()?;
        let next = self.cost()?;
        out.file
            .write_all(&group.encode())
            .map_err(|e| io_error(&e))?;
        out.count += 1;
        self.report.spill_bytes = next;
        Ok(())
    }

    fn merge(&mut self, left: Run, right: Run) -> Result<Run, String> {
        self.cost()?;
        let mut out = Writer::open(self.limits.directory)?;
        let (mut a, mut b) = (left.reader(), right.reader());
        let (mut x, mut y) = (a.read()?, b.read()?);
        while let (Some(mut first), Some(second)) = (x, y) {
            if first.key <= second.key {
                if first.key == second.key {
                    first.add(second);
                    y = b.read()?;
                }
                self.write(&mut out, first)?;
                x = a.read()?;
            } else {
                self.write(&mut out, second)?;
                y = b.read()?;
            }
        }
        self.drain(&mut out, x, a)?;
        self.drain(&mut out, y, b)?;
        out.finish()
    }

    fn drain(
        &mut self,
        out: &mut Writer,
        mut head: Option<Group>,
        mut tail: Reader,
    ) -> Result<(), String> {
        while let Some(row) = head {
            self.write(out, row)?;
            head = tail.read()?;
        }
        Ok(())
    }

    fn flush(&mut self, rows: &mut Vec<Group>, levels: &mut [Option<Run>]) -> Result<(), String> {
        self.cost()?;
        collapse(rows);
        let mut out = Writer::open(self.limits.directory)?;
        for row in rows.drain(..) {
            self.write(&mut out, row)?;
        }
        self.report.partitions += 1;
        let mut run = out.finish()?;
        for slot in levels {
            if let Some(other) = slot.take() {
                run = self.merge(other, run)?;
            } else {
                *slot = Some(run);
                return Ok(());
            }
        }
        Err(error_text!(group_count).into())
    }

    fn finish(
        mut self,
        mut rows: Vec<Group>,
        mut levels: [Option<Run>; 64],
    ) -> Result<Groups, String> {
        self.check()?;
        if self.report.partitions == 0 {
            collapse(&mut rows);
            self.check()?;
            return Ok(Groups {
                report: self.report,
                data: Source::Memory(rows.into_iter()),
            });
        }
        self.flush(&mut rows, &mut levels)?;
        let mut runs = levels.into_iter().flatten();
        let mut final_run = runs.next().expect("nonempty spilled input");
        for run in runs {
            final_run = self.merge(final_run, run)?;
        }
        self.check()?;
        Ok(Groups {
            report: self.report,
            data: Source::Disk(final_run.reader()),
        })
    }
}

fn collapse(rows: &mut Vec<Group>) {
    rows.sort_unstable_by_key(|row| row.key);
    rows.dedup_by(|later, first| {
        if first.key != later.key {
            return false;
        }
        first.add(*later);
        true
    });
}

fn column<'a>(batch: &'a RecordBatch, name: &str) -> Result<&'a Int64Array, String> {
    let schema = batch.schema();
    let mut matching = schema
        .fields()
        .iter()
        .enumerate()
        .filter(|(_, field)| field.name() == name);
    let fail = || format!(error_text!(group_columns), name);
    let (index, _) = matching.next().ok_or_else(fail)?;
    if matching.next().is_some() {
        return Err(fail());
    }
    batch.column(index).as_any().downcast_ref().ok_or_else(fail)
}

/// Reduce nullable i64 values by nullable i64 keys, independently of batch boundaries.
/// The cancellation callback observes progress during ingestion and external merges.
/// The iterator owns the last temporary file and closes it on drop.
pub fn group_i64(
    batches: impl IntoIterator<Item = Result<RecordBatch, String>>,
    key: &str,
    value: &str,
    limits: Limits<'_>,
    mut cancelled: impl FnMut(Report) -> bool,
) -> Result<Groups, String> {
    let mut job = Job {
        limits,
        report: Report::default(),
        cancelled: &mut cancelled,
    };
    let mut rows = Vec::new();
    if limits.partition_rows == 0 || rows.try_reserve_exact(limits.partition_rows).is_err() {
        return Err(error_text!(group_partition).into());
    }
    let mut levels = std::array::from_fn(|_| None);
    let mut input = batches.into_iter();
    loop {
        job.check()?;
        let Some(batch) = input.next() else {
            break;
        };
        let batch = batch?;
        let keys = column(&batch, key)?;
        let values = column(&batch, value)?;
        for (k, v) in keys.iter().zip(values) {
            job.check()?;
            if rows.len() == limits.partition_rows {
                job.flush(&mut rows, &mut levels)?;
            }
            job.report.rows = job
                .report
                .rows
                .checked_add(1)
                .ok_or(error_text!(group_count))?;
            rows.push(Group::new(k, v));
            job.report.peak_rows = job.report.peak_rows.max(rows.len());
        }
    }
    job.finish(rows, levels)
}
