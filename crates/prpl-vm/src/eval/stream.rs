//! Lazy stream pipelines, generators, file line/chunk streaming, and `yield`.

use super::{Control, StreamConsumer, StreamStage, Vm};
use crate::value::{StreamOp, Value, size_deep_value, size_of_value};
use prpl_syntax::ast::{Block, Expr, Pattern};
use prpl_syntax::bindings::Bindings;
use std::io::{BufRead, BufReader};
use std::path::Path;

impl Vm<'_> {
    pub(crate) fn materialize_stream(&mut self, op: StreamOp) -> Result<Vec<Value>, Control> {
        self.drive_stream(op, None)
    }

    pub(super) fn eval_for_stream(
        &mut self,
        op: StreamOp,
        pat: &Pattern,
        body: &Block,
        line: usize,
    ) -> Result<Value, Control> {
        let prev_yield = self.yield_buf.replace(Vec::new());
        let res = self.drive_stream(op, Some((pat.clone(), body.clone(), line)));
        let yielded = self.yield_buf.take().unwrap_or_default();
        self.yield_buf = prev_yield;
        res?;
        if yielded.is_empty() && !prpl_syntax::ast::block_has_yield(body) {
            Ok(Value::Void)
        } else {
            let val = Value::List(yielded);
            self.charge_alloc(size_of_value(&val), line)?;
            Ok(val)
        }
    }

    fn drive_stream(
        &mut self,
        op: StreamOp,
        for_loop: Option<(Pattern, Block, usize)>,
    ) -> Result<Vec<Value>, Control> {
        let mut stages = Vec::new();
        let mut cur = op;
        loop {
            match cur {
                StreamOp::Gen { fd, args, .. } => {
                    stages.reverse();
                    let prev = self.stream_consumer.replace(StreamConsumer {
                        stages,
                        out: Vec::new(),
                        for_loop,
                    });
                    let ctrl = self.run_fn_body(&fd, &args);
                    let consumer = self.stream_consumer.take();
                    self.stream_consumer = prev;
                    return match ctrl {
                        Ok(_) | Err(Control::StopGenerator) => {
                            Ok(consumer.map_or_else(Vec::new, |c| c.out))
                        }
                        Err(other) => Err(other),
                    };
                }
                StreamOp::Filter { inner, pred, line } => {
                    stages.push(StreamStage::Filter { pred, line });
                    cur = *inner;
                }
                StreamOp::Map { inner, func, line } => {
                    stages.push(StreamStage::Map { func, line });
                    cur = *inner;
                }
                StreamOp::Take { limit: 0, .. } => return Ok(Vec::new()),
                StreamOp::Take { inner, limit } => {
                    stages.push(StreamStage::Take { remaining: limit });
                    cur = *inner;
                }
                StreamOp::FileLines {
                    path,
                    virtual_content,
                } => {
                    stages.reverse();
                    return self.drive_file_lines_stream(
                        path.as_deref(),
                        virtual_content.as_deref(),
                        stages,
                        for_loop,
                    );
                }
                StreamOp::FileChunks {
                    path,
                    virtual_content,
                    chunk_bytes,
                } => {
                    stages.reverse();
                    return self.drive_file_chunks_stream(
                        path.as_deref(),
                        virtual_content.as_deref(),
                        chunk_bytes,
                        stages,
                        for_loop,
                    );
                }
            }
        }
    }

    fn drive_file_lines_stream(
        &mut self,
        path: Option<&Path>,
        virtual_content: Option<&str>,
        stages: Vec<StreamStage>,
        for_loop: Option<(Pattern, Block, usize)>,
    ) -> Result<Vec<Value>, Control> {
        let prev = self.stream_consumer.replace(StreamConsumer {
            stages,
            out: Vec::new(),
            for_loop,
        });
        let term = if let Some(raw) = virtual_content {
            self.feed_virtual_lines(raw)
        } else if path == Some(Path::new("-")) {
            let stdin = std::io::stdin();
            let lock = stdin.lock();
            self.feed_reader_lines(BufReader::with_capacity(65_536, lock))
        } else if let Some(p) = path
            && let Ok(file) = std::fs::File::open(p)
        {
            self.feed_reader_lines(BufReader::with_capacity(65_536, file))
        } else {
            None
        };
        let consumer = self.stream_consumer.take();
        self.stream_consumer = prev;
        match term {
            None | Some(Control::StopGenerator) => Ok(consumer.map_or_else(Vec::new, |c| c.out)),
            Some(other) => Err(other),
        }
    }

    fn feed_virtual_lines(&mut self, raw: &str) -> Option<Control> {
        for line in raw.lines() {
            let ctrl = self.feed_stream_consumer(Value::Text(line.to_owned()));
            if !matches!(ctrl, Control::Next) {
                return Some(ctrl);
            }
        }
        None
    }

    fn feed_reader_lines<R: BufRead>(&mut self, mut reader: R) -> Option<Control> {
        let mut buf = String::new();
        loop {
            buf.clear();
            match reader.read_line(&mut buf) {
                Ok(0) | Err(_) => return None,
                Ok(_) => {
                    let trimmed = buf.trim_end_matches(['\r', '\n']);
                    let ctrl = self.feed_stream_consumer(Value::Text(trimmed.to_owned()));
                    if !matches!(ctrl, Control::Next) {
                        return Some(ctrl);
                    }
                }
            }
        }
    }

    fn drive_file_chunks_stream(
        &mut self,
        path: Option<&Path>,
        virtual_content: Option<&str>,
        chunk_bytes: usize,
        stages: Vec<StreamStage>,
        for_loop: Option<(Pattern, Block, usize)>,
    ) -> Result<Vec<Value>, Control> {
        let prev = self.stream_consumer.replace(StreamConsumer {
            stages,
            out: Vec::new(),
            for_loop,
        });
        let term = if let Some(raw) = virtual_content {
            self.feed_virtual_chunks(raw, chunk_bytes)
        } else if let Some(p) = path
            && let Ok(file) = std::fs::File::open(p)
        {
            self.feed_reader_chunks(BufReader::with_capacity(65_536, file), chunk_bytes)
        } else {
            None
        };
        let consumer = self.stream_consumer.take();
        self.stream_consumer = prev;
        match term {
            None | Some(Control::StopGenerator) => Ok(consumer.map_or_else(Vec::new, |c| c.out)),
            Some(other) => Err(other),
        }
    }

    fn feed_virtual_chunks(&mut self, raw: &str, chunk_bytes: usize) -> Option<Control> {
        let mut acc = String::with_capacity(chunk_bytes.min(262_144));
        for line in raw.split_inclusive('\n') {
            if let Some(ctrl) = self.push_chunk_line(&mut acc, line, chunk_bytes) {
                return Some(ctrl);
            }
        }
        self.flush_chunk_tail(&mut acc)
    }

    fn feed_reader_chunks<R: BufRead>(
        &mut self,
        mut reader: R,
        chunk_bytes: usize,
    ) -> Option<Control> {
        let mut acc = String::with_capacity(chunk_bytes.min(262_144));
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => return self.flush_chunk_tail(&mut acc),
                Ok(_) => {
                    if let Some(ctrl) = self.push_chunk_line(&mut acc, &line, chunk_bytes) {
                        return Some(ctrl);
                    }
                }
            }
        }
    }

    fn push_chunk_line(
        &mut self,
        acc: &mut String,
        line: &str,
        chunk_bytes: usize,
    ) -> Option<Control> {
        if !acc.is_empty() && acc.len() + line.len() > chunk_bytes {
            let chunk = std::mem::take(acc);
            let ctrl = self.feed_stream_consumer(Value::Text(chunk));
            if !matches!(ctrl, Control::Next) {
                return Some(ctrl);
            }
        }
        acc.push_str(line);
        None
    }

    fn flush_chunk_tail(&mut self, acc: &mut String) -> Option<Control> {
        if acc.is_empty() {
            return None;
        }
        let ctrl = self.feed_stream_consumer(Value::Text(std::mem::take(acc)));
        if matches!(ctrl, Control::Next) {
            None
        } else {
            Some(ctrl)
        }
    }

    pub(super) fn exec_yield(&mut self, value: &Expr, line: usize) -> Control {
        if let Err(c) = self.step(line) {
            return c;
        }
        let val = match self.eval_expr(value) {
            Ok(v) => v,
            Err(c) => return c,
        };
        if self.stream_consumer.is_some() {
            return self.feed_stream_consumer(val);
        }
        if let Some(buf) = &mut self.yield_buf {
            buf.push(val);
        }
        Control::Next
    }

    fn feed_stream_consumer(&mut self, value: Value) -> Control {
        let Some(mut consumer) = self.stream_consumer.take() else {
            return Control::Next;
        };
        let result = self.feed_stream_value(&mut consumer, value);
        self.stream_consumer = Some(consumer);
        result
    }

    fn feed_stream_value(&mut self, consumer: &mut StreamConsumer, mut value: Value) -> Control {
        let mut next = Control::Next;
        for stage in &mut consumer.stages {
            match stage {
                StreamStage::Take { remaining } => {
                    *remaining -= 1;
                    if *remaining == 0 {
                        next = Control::StopGenerator;
                    }
                }
                StreamStage::Filter { pred, line } => {
                    match self.invoke_value(pred.clone(), vec![value.clone()], *line) {
                        Ok(Value::Bool(true)) => {}
                        Ok(_) => return next,
                        Err(control) => return control,
                    }
                }
                StreamStage::Map { func, line } => {
                    value = match self.invoke_value(func.clone(), vec![value], *line) {
                        Ok(mapped) => mapped,
                        Err(control) => return control,
                    };
                }
            }
        }
        if let Some((pat, body, line)) = &consumer.for_loop {
            if let Err(control) = self.step(*line) {
                return control;
            }
            self.scopes.push(Bindings::default());
            self.push_mem_scope();
            self.bind_pattern(pat, value);
            let result = self.exec_block(body);
            self.pop_mem_scope(0);
            self.scopes.pop();
            return match result {
                Control::Next | Control::Skip => next,
                Control::Stop => Control::StopGenerator,
                other => other,
            };
        }
        // Transfer collected bytes to the parent scope before the generator resumes.
        self.regions
            .promote(self.live_bytes, 1, size_deep_value(&value));
        consumer.out.push(value);
        next
    }
}
