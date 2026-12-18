//! Queue and board operations over VM-owned state.
use crate::board::Board;
use crate::eval::{Control, Vm, as_i64};
use crate::value::{Value, VmFault, show_value};
use prpl_stdlib::RingBuf;

impl Vm<'_> {
    pub(super) fn eval_std_queue_call(
        &mut self,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match func {
            "ring" => self.open_ring(args, line).map(Some),
            "push" => {
                if let Some(Value::RingHandle(id)) = args.first()
                    && let Some(ring) = self.edit_ring(*id)
                    && let Some(val) = args.get(1)
                {
                    let evicted = ring.push_returning_evicted(val.clone());
                    return Ok(Some(evicted.unwrap_or(Value::Null)));
                }
                Ok(Some(Value::Null))
            }
            "pop" => {
                if let Some(Value::RingHandle(id)) = args.first()
                    && let Some(ring) = self.edit_ring(*id)
                {
                    return Ok(Some(ring.pop().unwrap_or(Value::Null)));
                }
                Ok(Some(Value::Null))
            }
            "items" => {
                if let Some(Value::RingHandle(id)) = args.first()
                    && let Some(ring) = self.rings.get(*id)
                {
                    return Ok(Some(Value::List(ring.items())));
                }
                Ok(Some(Value::List(Vec::new())))
            }
            "len" => {
                let n = if let Some(Value::RingHandle(id)) = args.first()
                    && let Some(ring) = self.rings.get(*id)
                {
                    ring.len()
                } else {
                    0
                };
                Ok(Some(Value::Int(i64::try_from(n).unwrap_or(0))))
            }
            _ => Ok(None),
        }
    }

    fn open_ring(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        let raw_cap = as_i64(args.first());
        if raw_cap <= 0 {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F005,
                line,
                prpl_diag::native::RING_CAPACITY_MUST_BE_POSITIVE,
            )));
        }
        let cap = usize::try_from(raw_cap).unwrap_or(1);
        let id = self.rings.len();
        self.rings.push(RingBuf::new(cap));
        Ok(Value::RingHandle(id))
    }

    pub(super) fn eval_std_board_call(
        &mut self,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match func {
            "open" => {
                let id = self.boards.len();
                self.boards.push(Board::open(args, line)?);
                Ok(Some(Value::BoardHandle(id)))
            }
            "set" | "put" => {
                if let [Value::BoardHandle(id), k, v, ..] = args {
                    self.write_row(*id, show_value(k), Some(v.clone()));
                }
                Ok(Some(Value::Void))
            }
            "get" => {
                if let [Value::BoardHandle(id), k, ..] = args
                    && let Some(board) = self.boards.get(*id)
                {
                    return Ok(Some(board.read(k).unwrap_or(Value::Null)));
                }
                Ok(Some(Value::Null))
            }
            "get_or_make" => self.board_get_or_make(args, line).map(Some),
            "len" => {
                let n = match args.first() {
                    Some(Value::BoardHandle(id)) => self.boards.get(*id).map_or(0, Board::len),
                    _ => 0,
                };
                Ok(Some(Value::Int(i64::try_from(n).unwrap_or(0))))
            }
            "keys" => {
                let keys = match args.first() {
                    Some(Value::BoardHandle(id)) => {
                        self.boards.get(*id).map_or_else(Vec::new, |b| {
                            b.keys().into_iter().map(Value::Text).collect()
                        })
                    }
                    _ => Vec::new(),
                };
                Ok(Some(Value::List(keys)))
            }
            "delete" => {
                let removed = match (args.first(), args.get(1)) {
                    (Some(Value::BoardHandle(id)), Some(k)) => {
                        self.write_row(*id, show_value(k), None)
                    }
                    _ => false,
                };
                Ok(Some(Value::Bool(removed)))
            }
            _ => Ok(None),
        }
    }

    fn board_get_or_make(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        let [Value::BoardHandle(id), key, maker, ..] = args else {
            return Ok(Value::Null);
        };
        let key = show_value(key);
        if let Some(board) = self.boards.get(*id)
            && let Some(value) = board.get(&key)
        {
            return Ok(value);
        }
        let made = self.invoke_value(maker.clone(), Vec::new(), line)?;
        self.write_row(*id, key, Some(made.clone()));
        Ok(made)
    }
}
