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

  action recv_frame(valid_magic: bool, valid_flags: bool, valid_mac: bool) = all {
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

  action finish = all {
    state == "dispatch" or state == "rejected",
    state' = "idle",
    authed' = false,
    flags_valid' = false,
  }

  val inv_no_unauthed_dispatch = (state == "dispatch") implies (authed and flags_valid)
}
