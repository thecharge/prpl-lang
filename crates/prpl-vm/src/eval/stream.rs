//! Lazy stream pipelines, generators, file line/chunk streaming, and `yield`.

#[cfg(not(target_arch = "wasm32"))]
use super::StreamHttpSink;
use super::{Control, StreamConsumer, StreamStage, Vm};
use crate::value::Bindings;
use crate::value::{StreamOp, Value, size_deep_value};
use prpl_syntax::ast::{Block, Expr, Pattern};
use std::io::{BufRead, BufReader};
use std::path::Path;

fn chunk_read_error() -> Control {
    Control::Fault(crate::value::VmFault::new(
        prpl_diag::code::F005,
        0,
        prpl_diag::native::CANNOT_READ_FILE,
    ))
}

impl Vm<'_> {
    pub(crate) fn materialize_stream(&mut self, op: StreamOp) -> Result<Vec<Value>, Control> {
        self.drive_stream(op, None)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn stream_to_http(
        &mut self,
        op: StreamOp,
        sink: StreamHttpSink,
    ) -> Result<(), Control> {
        self.drive_stream_with_sink(op, None, Some(sink))?;
        Ok(())
    }

    pub(super) fn eval_for_stream(
        &mut self,
        op: StreamOp,
        pat: &Pattern,
        body: &Block,
        line: usize,
    ) -> Result<Value, Control> {
        self.drive_stream(op, Some((pat.clone(), body.clone(), line)))?;
        Ok(Value::Void)
    }

    fn begin_stream(
        &mut self,
        stages: Vec<StreamStage>,
        for_loop: Option<(Pattern, Block, usize)>,
        #[cfg(not(target_arch = "wasm32"))] http_sink: Option<StreamHttpSink>,
        yield_guard: Option<prpl_syntax::range_guard::Guard>,
        yield_check_ty: Option<prpl_syntax::ast::TypeExpr>,
    ) {
        let parent = self.stream_consumer.take();
        self.stream_consumer = Some(Box::new(StreamConsumer {
            level: parent.as_ref().map_or(0, |p| p.level + 1),
            parent,
            yield_guard,
            yield_check_ty,
            returned: None,
            caller_base: self.call_base,
            caller_depth: self.scopes.len(),
            suspended: Vec::new(),
            stages,
            out: Vec::new(),
            for_loop,
            #[cfg(not(target_arch = "wasm32"))]
            http_sink,
        }));
    }

    fn finish_stream(&mut self, term: Option<Control>) -> Result<Vec<Value>, Control> {
        let Some(consumer) = self.stream_consumer.take() else {
            return term.map_or_else(|| Ok(Vec::new()), Err);
        };
        self.stream_consumer = consumer.parent;
        match term {
            None => Ok(consumer.out),
            Some(Control::StopGenerator(level)) if level == consumer.level => {
                consumer.returned.map_or(Ok(consumer.out), Err)
            }
            Some(other) => Err(other),
        }
    }

    fn drive_stream(
        &mut self,
        op: StreamOp,
        for_loop: Option<(Pattern, Block, usize)>,
    ) -> Result<Vec<Value>, Control> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.drive_stream_with_sink(op, for_loop, None)
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.drive_stream_with_sink(op, for_loop)
        }
    }

    fn drive_stream_with_sink(
        &mut self,
        op: StreamOp,
        for_loop: Option<(Pattern, Block, usize)>,
        #[cfg(not(target_arch = "wasm32"))] http_sink: Option<StreamHttpSink>,
    ) -> Result<Vec<Value>, Control> {
        let mut stages = Vec::new();
        let mut cur = op;
        loop {
            match cur {
                StreamOp::Gen { fd, args, line } => {
                    stages.reverse();
                    let yield_check_ty = fd.ret.as_ref().and_then(|ret| {
                        crate::validate::checks::has_check_predicate(&ret.ok_ty, &|k| {
                            self.records.get(k)
                        })
                        .then(|| ret.ok_ty.clone())
                    });
                    let plan = if yield_check_ty.is_some() {
                        None
                    } else {
                        fd.ret.as_ref().and_then(|ret| {
                            prpl_syntax::range_guard::Guard::compile(&ret.ok_ty, |key| {
                                self.records.get(key)
                            })
                        })
                    };
                    #[cfg(not(target_arch = "wasm32"))]
                    self.begin_stream(stages, for_loop, http_sink, plan, yield_check_ty);
                    #[cfg(target_arch = "wasm32")]
                    self.begin_stream(stages, for_loop, plan, yield_check_ty);
                    let ctrl = self.run_fn_body(&fd, &args, line);
                    return self.finish_stream(ctrl.err());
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
                        #[cfg(not(target_arch = "wasm32"))]
                        http_sink,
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
                        #[cfg(not(target_arch = "wasm32"))]
                        http_sink,
                    );
                }
                #[cfg(not(target_arch = "wasm32"))]
                StreamOp::HttpLines { reader } => {
                    stages.reverse();
                    self.begin_stream(stages, for_loop, http_sink, None, None);
                    let term = self.feed_http_lines(&reader);
                    return self.finish_stream(term);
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
        #[cfg(not(target_arch = "wasm32"))] http_sink: Option<StreamHttpSink>,
    ) -> Result<Vec<Value>, Control> {
        #[cfg(not(target_arch = "wasm32"))]
        self.begin_stream(stages, for_loop, http_sink, None, None);
        #[cfg(target_arch = "wasm32")]
        self.begin_stream(stages, for_loop, None, None);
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
        self.finish_stream(term)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn feed_http_lines(
        &mut self,
        reader: &std::sync::Arc<
            std::sync::Mutex<crate::builtins_rt::http_client_vm::HttpStreamReader>,
        >,
    ) -> Option<Control> {
        loop {
            let line = reader.lock().ok().and_then(|mut guard| guard.next_line())?;
            let ctrl = self.feed_stream_consumer(Value::Text(line));
            if !matches!(ctrl, Control::Next) {
                return Some(ctrl);
            }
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
        #[cfg(not(target_arch = "wasm32"))] http_sink: Option<StreamHttpSink>,
    ) -> Result<Vec<Value>, Control> {
        #[cfg(not(target_arch = "wasm32"))]
        self.begin_stream(stages, for_loop, http_sink, None, None);
        #[cfg(target_arch = "wasm32")]
        self.begin_stream(stages, for_loop, None, None);
        let term = if let Some(raw) = virtual_content {
            self.feed_reader_chunks(raw.as_bytes(), chunk_bytes)
        } else if let Some(p) = path
            && let Ok(file) = std::fs::File::open(p)
        {
            self.feed_reader_chunks(BufReader::with_capacity(65_536, file), chunk_bytes)
        } else {
            Some(chunk_read_error())
        };
        self.finish_stream(term)
    }

    fn feed_reader_chunks<R: BufRead>(
        &mut self,
        mut reader: R,
        chunk_bytes: usize,
    ) -> Option<Control> {
        use prpl_constants::memory::MAX_RECORD_BYTES;
        let mut acc = Vec::with_capacity(chunk_bytes);
        let mut offset = 0u64;
        loop {
            let Ok(block) = reader.fill_buf() else {
                return Some(chunk_read_error());
            };
            if block.is_empty() && acc.is_empty() {
                return None;
            }
            if acc.len() < chunk_bytes && !block.is_empty() {
                let take = block.len().min(chunk_bytes - acc.len());
                acc.extend_from_slice(&block[..take]);
                reader.consume(take);
                continue;
            }
            let length = if block.is_empty() {
                acc.len()
            } else if let Some(end) = acc.iter().rposition(|b| *b == b'\n') {
                end + 1
            } else {
                let end = block.iter().position(|b| *b == b'\n');
                let take = end.map_or(block.len(), |i| i + 1);
                if take > MAX_RECORD_BYTES - acc.len() {
                    let msg = format!("{} {offset}", prpl_diag::native::RECORD_TOO_LONG);
                    return Some(Control::Fault(crate::value::VmFault::new(
                        prpl_diag::code::F005,
                        0,
                        msg,
                    )));
                }
                acc.extend_from_slice(&block[..take]);
                reader.consume(take);
                if end.is_none() {
                    continue;
                }
                acc.len()
            };
            let tail = acc.split_off(length);
            let Ok(chunk) = String::from_utf8(std::mem::replace(&mut acc, tail)) else {
                return Some(chunk_read_error());
            };
            offset += length as u64;
            let ctrl = self.feed_stream_consumer(Value::Text(chunk));
            if !matches!(ctrl, Control::Next) {
                return Some(ctrl);
            }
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
        if let Some(consumer) = &self.stream_consumer {
            if let Some(check_ty) = consumer.yield_check_ty.clone() {
                if let Err(failure) = self.check_type_contract(&val, &check_ty, line) {
                    return failure;
                }
            } else if let Some(plan) = &consumer.yield_guard
                && let Err(failure) = crate::validate::guards::check(plan, &val, &[], line)
            {
                return failure;
            }
            return self.feed_stream_consumer(val);
        }
        if let Some(buf) = &self.yield_buf
            && let Err(failure) = self.check_collection(buf.len() + 1, self.yield_line)
        {
            return failure;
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
        // Hide generator bindings while the loop runs. Keep their slots so
        // assignment still promotes values across the right number of regions.
        let base = std::mem::replace(&mut self.call_base, consumer.caller_base);
        let depth = consumer.caller_depth;
        consumer
            .suspended
            .extend(self.scopes[depth..].iter_mut().map(std::mem::take));
        let result = self.feed_stream_value(&mut consumer, value);
        self.scopes[depth..].swap_with_slice(&mut consumer.suspended);
        consumer.suspended.clear();
        self.call_base = base;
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
                        next = Control::StopGenerator(consumer.level);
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
            self.push_scope(Bindings::default());
            self.push_mem_scope();
            self.bind_pattern(pat, value);
            // The body belongs to the caller. A yield here forwards one
            // item to that caller's consumer, not back to its own input.
            self.stream_consumer = consumer.parent.take();
            let result = self.exec_block(body);
            consumer.parent = self.stream_consumer.take();
            self.pop_mem_scope(0);
            self.pop_scope();
            return match result {
                Control::Next | Control::Skip => next,
                Control::Stop => Control::StopGenerator(consumer.level),
                returned @ Control::Return(..) => {
                    consumer.returned = Some(returned);
                    Control::StopGenerator(consumer.level)
                }
                other => other,
            };
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(sink) = &mut consumer.http_sink {
            return if write_http_stream_item(sink, &value) {
                next
            } else {
                Control::StopGenerator(consumer.level)
            };
        }
        // Transfer collected bytes to the parent scope before the generator resumes.
        self.regions
            .promote(self.live_bytes, 1, size_deep_value(&value));
        consumer.out.push(value);
        next
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn write_http_stream_item(sink: &mut StreamHttpSink, value: &Value) -> bool {
    use std::io::Write;
    match sink {
        StreamHttpSink::Chunked(tcp) => {
            let owned;
            let text = match value {
                Value::Text(s) | Value::JsonText(s) => s.as_str(),
                other => {
                    owned = crate::value::show_value(other);
                    owned.as_str()
                }
            };
            if text.is_empty() {
                return true;
            }
            write!(tcp, "{:x}\r\n{text}\r\n", text.len()).is_ok() && tcp.flush().is_ok()
        }
        StreamHttpSink::Sse(tcp) => {
            let wire = crate::builtins_rt::http_helpers::format_sse_wire(value);
            tcp.write_all(wire.as_bytes()).is_ok() && tcp.flush().is_ok()
        }
    }
}
