// Quint protocol model for @stage TCP RPC framing and HMAC-SHA256 authentication.
module stage_rpc_protocol {
  var state: str
  var authed: bool
  var flags_valid: bool

  action init = all {
    state' = "idle",
    authed' = false,
    flags_valid' = false,
  }

  action recv_frame(valid_magic: bool, valid_flags: bool, valid_mac: bool): bool = all {
    state == "idle",
    if (valid_magic and valid_flags and valid_mac) all {
      state' = "dispatch",
      authed' = true,
      flags_valid' = true,
    } else all {
      state' = "rejected",
      authed' = false,
      flags_valid' = valid_flags,
    }
  }

  action finish: bool = all {
    state == "dispatch" or state == "rejected",
    state' = "idle",
    authed' = false,
    flags_valid' = false,
  }

  action step = {
    nondet magic = oneOf(Set(true, false))
    nondet flags = oneOf(Set(true, false))
    nondet mac = oneOf(Set(true, false))
    any {
      recv_frame(magic, flags, mac),
      finish,
    }
  }

  val inv_no_unauthed_dispatch: bool =
    (state == "dispatch") implies (authed and flags_valid)

  val inv_valid_state: bool =
    state == "idle" or state == "dispatch" or state == "rejected"

  val inv_all: bool = inv_no_unauthed_dispatch and inv_valid_state

  run validAndInvalidFrameTest =
    init
      .then(recv_frame(true, true, false))
      .expect(state == "rejected" and not(authed) and inv_all)
      .then(finish)
      .then(recv_frame(true, true, true))
      .expect(state == "dispatch" and authed and flags_valid and inv_all)
      .then(finish)
      .expect(state == "idle" and inv_all)
}
