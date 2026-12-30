//! Unit tests for `wave_c3_calls.rs` (`hid`, `usb`, `sdio`, `ram`, `ble`, `wifi`, `mqtt`, `coap`, `quic`, `grpc`, `rpc`, `pqc`, and transport hooks).

use super::net_calls::NetState;
use super::wave_c3_calls::{eval_proto_transport, eval_std_wave_c3_module};
use crate::eval::{Vm, VmConfig};
use crate::value::Value;
use std::io::Write;
use std::net::TcpListener;

fn txt(s: &str) -> Value {
    Value::Text(s.to_owned())
}

fn rec_field<'a>(v: &'a Value, k: &str) -> &'a Value {
    match v {
        Value::Record(m) => m.get(k).unwrap_or_else(|| panic!("missing field {k}")),
        other => panic!("expected Record, got {other:?}"),
    }
}

fn as_text(v: &Value) -> &str {
    match v {
        Value::Text(s) => s.as_str(),
        other => panic!("expected Text, got {other:?}"),
    }
}

fn is_err(v: &Value) -> bool {
    matches!(v, Value::Err { .. })
}

#[test]
fn device_protocols_hid_and_usb() {
    let rep =
        eval_std_wave_c3_module("hid", "encode_report", &[Value::Int(1), txt("aabb")]).expect("ok");
    let hid_dec = eval_std_wave_c3_module("hid", "decode_report", &[rep]).expect("ok");
    assert_eq!(
        (
            rec_field(&hid_dec, "report_id"),
            as_text(rec_field(&hid_dec, "payload_hex")),
            rec_field(&hid_dec, "valid")
        ),
        (&Value::Int(1), "aabb", &Value::Bool(true))
    );
    assert!(matches!(rec_field(&hid_dec, "checksum"), Value::Int(_)));

    let desc =
        eval_std_wave_c3_module("hid", "parse_descriptor", &[txt("0501090675089504")]).expect("ok");
    for (k, v) in [
        ("usage_page", 1),
        ("usage", 6),
        ("report_size", 8),
        ("report_count", 4),
        ("item_count", 4),
    ] {
        assert_eq!(rec_field(&desc, k), &Value::Int(v));
    }
    assert_eq!(
        eval_std_wave_c3_module("hid", "checksum", &[txt("0102")]),
        Some(Value::Int(3))
    );
    assert!(is_err(
        &eval_std_wave_c3_module("hid", "decode_report", &[txt("zz")]).expect("ok")
    ));
    assert!(is_err(
        &eval_std_wave_c3_module("hid", "parse_descriptor", &[txt("zz")]).expect("ok")
    ));
    assert_eq!(eval_std_wave_c3_module("hid", "unknown", &[]), None);
}

#[test]
fn device_protocols_usb() {
    let setup = eval_std_wave_c3_module(
        "usb",
        "encode_setup",
        &[
            Value::Int(0x80),
            Value::Int(6),
            Value::Int(0x0100),
            Value::Int(0),
            Value::Int(18),
        ],
    )
    .expect("ok");
    let usb_dec = eval_std_wave_c3_module("usb", "decode_setup", &[setup]).expect("ok");
    for (k, v) in [
        ("bm_request_type", 0x80),
        ("b_request", 6),
        ("w_value", 0x0100),
        ("w_index", 0),
        ("w_length", 18),
    ] {
        assert_eq!(rec_field(&usb_dec, k), &Value::Int(v));
    }
    assert!(is_err(
        &eval_std_wave_c3_module("usb", "decode_setup", &[txt("00")]).expect("ok")
    ));
    assert!(
        matches!(eval_std_wave_c3_module("usb", "crc5", &[Value::Int(0x705)]).expect("ok"), Value::Int(v) if (0..32).contains(&v))
    );
    assert!(
        matches!(eval_std_wave_c3_module("usb", "crc16", &[txt("0102")]).expect("ok"), Value::Int(v) if (0..=0xffff).contains(&v))
    );
    assert_eq!(eval_std_wave_c3_module("usb", "unknown", &[]), None);
}

#[test]
fn device_protocols_sdio_and_ram() {
    let cmd = eval_std_wave_c3_module("sdio", "encode_cmd", &[Value::Int(52), Value::Int(0x1234)])
        .expect("ok");
    let sdec = eval_std_wave_c3_module("sdio", "decode_cmd", &[cmd]).expect("ok");
    assert_eq!(
        (
            rec_field(&sdec, "cmd_index"),
            rec_field(&sdec, "arg"),
            rec_field(&sdec, "valid")
        ),
        (&Value::Int(52), &Value::Int(0x1234), &Value::Bool(true))
    );
    assert!(matches!(rec_field(&sdec, "crc7"), Value::Int(_)));
    assert!(is_err(
        &eval_std_wave_c3_module("sdio", "decode_cmd", &[txt("00")]).expect("ok")
    ));
    assert!(matches!(
        eval_std_wave_c3_module("sdio", "crc7", &[txt("4000000000")]).expect("ok"),
        Value::Int(_)
    ));
    assert!(matches!(
        eval_std_wave_c3_module("sdio", "block_crc16", &[txt("aabb")]).expect("ok"),
        Value::Int(_)
    ));
    assert_eq!(eval_std_wave_c3_module("sdio", "unknown", &[]), None);
}

#[test]
fn device_protocols_ram() {
    assert_eq!(
        eval_std_wave_c3_module("ram", "align_up", &[Value::Int(13), Value::Int(8)]),
        Some(Value::Int(16))
    );
    let lay = eval_std_wave_c3_module(
        "ram",
        "pool_layout",
        &[Value::Int(10), Value::Int(4), Value::Int(8)],
    )
    .expect("ok");
    for (k, v) in [
        ("stride", 16),
        ("count", 4),
        ("total_bytes", 64),
        ("align", 8),
        ("waste_per_block", 6),
    ] {
        assert_eq!(rec_field(&lay, k), &Value::Int(v));
    }
    assert!(is_err(
        &eval_std_wave_c3_module(
            "ram",
            "pool_layout",
            &[Value::Int(10), Value::Int(4), Value::Int(3)]
        )
        .expect("ok")
    ));
    assert!(matches!(
        eval_std_wave_c3_module("ram", "dma_checksum", &[txt("01020304")]).expect("ok"),
        Value::Int(_)
    ));
    assert_eq!(eval_std_wave_c3_module("ram", "unknown", &[]), None);
}

#[test]
fn net_protocols_ble_wifi_mqtt_and_coap() {
    let adv = eval_std_wave_c3_module(
        "ble",
        "encode_adv",
        &[txt("PRPL"), txt("180f"), Value::Int(6)],
    )
    .expect("ok");
    let adec = eval_std_wave_c3_module("ble", "decode_adv", &[adv]).expect("ok");
    assert_eq!(
        (
            as_text(rec_field(&adec, "name")),
            as_text(rec_field(&adec, "service_uuid_hex")),
            rec_field(&adec, "flags"),
            rec_field(&adec, "ad_count")
        ),
        ("PRPL", "180f", &Value::Int(6), &Value::Int(3))
    );
    assert!(is_err(
        &eval_std_wave_c3_module("ble", "decode_adv", &[txt("zz")]).expect("ok")
    ));

    assert_eq!(
        as_text(
            &eval_std_wave_c3_module("wifi", "wpa2_pmk_hex", &[txt("password"), txt("MyNet")])
                .expect("ok")
        )
        .len(),
        64
    );
    assert_eq!(
        eval_std_wave_c3_module("wifi", "validate_ssid", &[txt("MyNet")]),
        Some(Value::Bool(true))
    );
    assert_eq!(
        eval_std_wave_c3_module("wifi", "validate_ssid", &[txt("")]),
        Some(Value::Bool(false))
    );
}

#[test]
fn net_protocols_mqtt_and_coap() {
    assert!(
        !as_text(
            &eval_std_wave_c3_module("mqtt", "encode_connect", &[txt("c1"), Value::Int(60)])
                .expect("ok")
        )
        .is_empty()
    );
    let pubf = eval_std_wave_c3_module(
        "mqtt",
        "encode_publish",
        &[txt("a/b"), txt("hi"), Value::Int(1)],
    )
    .expect("ok");
    let pdec = eval_std_wave_c3_module("mqtt", "decode_publish", &[pubf]).expect("ok");
    assert_eq!(
        (
            as_text(rec_field(&pdec, "topic")),
            as_text(rec_field(&pdec, "payload")),
            rec_field(&pdec, "qos"),
            rec_field(&pdec, "packet_id")
        ),
        ("a/b", "hi", &Value::Int(1), &Value::Int(1))
    );
    assert!(is_err(
        &eval_std_wave_c3_module("mqtt", "decode_publish", &[txt("00")]).expect("ok")
    ));

    let pkt = eval_std_wave_c3_module(
        "coap",
        "encode_packet",
        &[
            Value::Int(0),
            Value::Int(1),
            Value::Int(42),
            txt("sensors/temp"),
            txt("22C"),
        ],
    )
    .expect("ok");
    let cdec = eval_std_wave_c3_module("coap", "decode_packet", &[pkt]).expect("ok");
    assert_eq!(
        (
            rec_field(&cdec, "msg_type"),
            rec_field(&cdec, "code"),
            rec_field(&cdec, "msg_id"),
            as_text(rec_field(&cdec, "path")),
            as_text(rec_field(&cdec, "payload"))
        ),
        (
            &Value::Int(0),
            &Value::Int(1),
            &Value::Int(42),
            "sensors/temp",
            "22C"
        )
    );
    assert!(is_err(
        &eval_std_wave_c3_module("coap", "decode_packet", &[txt("00")]).expect("ok")
    ));
    for m in ["ble", "wifi", "mqtt", "coap"] {
        assert_eq!(eval_std_wave_c3_module(m, "unknown", &[]), None);
    }
}

#[test]
fn net_protocols_quic_grpc_and_rpc() {
    let vi = eval_std_wave_c3_module("quic", "encode_varint", &[Value::Int(15293)]).expect("ok");
    let vdec = eval_std_wave_c3_module("quic", "decode_varint", &[vi]).expect("ok");
    assert_eq!(
        (rec_field(&vdec, "value"), rec_field(&vdec, "bytes_read")),
        (&Value::Int(15293), &Value::Int(2))
    );
    assert!(is_err(
        &eval_std_wave_c3_module("quic", "decode_varint", &[txt("zz")]).expect("ok")
    ));
    assert!(
        !as_text(
            &eval_std_wave_c3_module(
                "quic",
                "encode_initial_header",
                &[Value::Int(1), txt("aabb"), txt("ccdd")]
            )
            .expect("ok")
        )
        .is_empty()
    );

    let gf = eval_std_wave_c3_module("grpc", "encode_frame", &[txt("cafe"), Value::Bool(true)])
        .expect("ok");
    let gdec = eval_std_wave_c3_module("grpc", "decode_frame", &[gf]).expect("ok");
    assert_eq!(
        (
            rec_field(&gdec, "compressed"),
            rec_field(&gdec, "length"),
            as_text(rec_field(&gdec, "payload_hex"))
        ),
        (&Value::Bool(true), &Value::Int(2), "cafe")
    );
    assert!(is_err(
        &eval_std_wave_c3_module("grpc", "decode_frame", &[txt("00")]).expect("ok")
    ));
}

#[test]
fn net_protocols_rpc() {
    let tp = as_text(
        &eval_std_wave_c3_module(
            "rpc",
            "new_traceparent",
            &[txt(&"a".repeat(32)), txt(&"b".repeat(16))],
        )
        .expect("ok"),
    )
    .to_owned();
    assert_eq!(
        eval_std_wave_c3_module("rpc", "validate_traceparent", &[txt(&tp)]),
        Some(Value::Bool(true))
    );
    assert_eq!(
        eval_std_wave_c3_module("rpc", "validate_traceparent", &[txt("bad")]),
        Some(Value::Bool(false))
    );
    let rf = eval_std_wave_c3_module(
        "rpc",
        "encode_frame",
        &[Value::Int(7), txt("ping"), txt(&tp), txt("deadbeef")],
    )
    .expect("ok");
    let rdec = eval_std_wave_c3_module("rpc", "decode_frame", &[rf]).expect("ok");
    assert_eq!(
        (
            rec_field(&rdec, "req_id"),
            rec_field(&rdec, "flags"),
            as_text(rec_field(&rdec, "method")),
            as_text(rec_field(&rdec, "traceparent")),
            as_text(rec_field(&rdec, "payload_hex"))
        ),
        (
            &Value::Int(7),
            &Value::Int(0),
            "ping",
            tp.as_str(),
            "deadbeef"
        )
    );
    assert!(matches!(rec_field(&rdec, "crc32"), Value::Int(_)));
    assert!(is_err(
        &eval_std_wave_c3_module("rpc", "decode_frame", &[txt("00")]).expect("ok")
    ));
    for m in ["quic", "grpc", "rpc", "unknown_mod"] {
        assert_eq!(eval_std_wave_c3_module(m, "unknown", &[]), None);
    }
}

#[test]
fn pqc_hash_kem_dsa_slh_and_errors() {
    for (func, args, len) in [
        ("sha3_256", vec![txt("616263")], 64usize),
        ("sha3_512", vec![txt("616263")], 128),
        ("shake128", vec![txt("616263"), Value::Int(16)], 32),
        ("shake256", vec![txt("616263"), Value::Int(32)], 64),
    ] {
        assert_eq!(
            as_text(&eval_std_wave_c3_module("pqc", func, &args).expect("ok")).len(),
            len
        );
    }

    let (d, z, m) = ("11".repeat(32), "22".repeat(32), "33".repeat(32));
    let kem = eval_std_wave_c3_module("pqc", "mlkem768_keygen", &[txt(&d), txt(&z)]).expect("ok");
    let enc = eval_std_wave_c3_module(
        "pqc",
        "mlkem768_encaps",
        &[rec_field(&kem, "ek").clone(), txt(&m)],
    )
    .expect("ok");
    let ss = eval_std_wave_c3_module(
        "pqc",
        "mlkem768_decaps",
        &[rec_field(&kem, "dk").clone(), rec_field(&enc, "ct").clone()],
    )
    .expect("ok");
    assert_eq!(&ss, rec_field(&enc, "ss"));

    let dsa = eval_std_wave_c3_module("pqc", "mldsa65_keygen", &[txt(&d)]).expect("ok");
    let dsa_sig = eval_std_wave_c3_module(
        "pqc",
        "mldsa65_sign",
        &[rec_field(&dsa, "sk").clone(), txt("hello")],
    )
    .expect("ok");
    assert_eq!(
        eval_std_wave_c3_module(
            "pqc",
            "mldsa65_verify",
            &[rec_field(&dsa, "pk").clone(), txt("hello"), dsa_sig]
        ),
        Some(Value::Bool(true))
    );

    let (s1, s2, s3) = ("01".repeat(16), "02".repeat(16), "03".repeat(16));
    let slh = eval_std_wave_c3_module("pqc", "slh_dsa_keygen", &[txt(&s1), txt(&s2), txt(&s3)])
        .expect("ok");
    let slh_sig = eval_std_wave_c3_module(
        "pqc",
        "slh_dsa_sign",
        &[rec_field(&slh, "sk").clone(), txt("hi")],
    )
    .expect("ok");
    assert_eq!(
        eval_std_wave_c3_module(
            "pqc",
            "slh_dsa_verify",
            &[rec_field(&slh, "pk").clone(), txt("hi"), slh_sig]
        ),
        Some(Value::Bool(true))
    );

    let bad: Vec<(&str, Vec<Value>)> = vec![
        ("sha3_256", vec![txt("zz")]),
        ("shake128", vec![txt("00"), Value::Int(-1)]),
        ("shake256", vec![txt("00"), Value::Int(70_000)]),
        ("mlkem768_keygen", vec![txt("00"), txt(&z)]),
        ("mlkem768_encaps", vec![txt("00"), txt(&m)]),
        ("mlkem768_decaps", vec![txt("00"), txt("00")]),
        ("mldsa65_keygen", vec![txt("00")]),
        ("mldsa65_sign", vec![txt("zz"), txt("h")]),
        ("mldsa65_verify", vec![txt("zz"), txt("h"), txt("00")]),
        ("slh_dsa_keygen", vec![txt("00"), txt(&s2), txt(&s3)]),
        ("slh_dsa_sign", vec![txt("00"), txt("h")]),
        ("slh_dsa_verify", vec![txt("00"), txt("h"), txt("00")]),
    ];
    for (func, args) in bad {
        assert!(is_err(
            &eval_std_wave_c3_module("pqc", func, &args).expect("ok")
        ));
    }
    assert_eq!(eval_std_wave_c3_module("pqc", "unknown", &[]), None);
}

#[test]
fn proto_transport_udp_loopback() {
    let cfg = VmConfig::default();
    let mut vm = Vm::new(&cfg);
    let s1 = vm
        .eval_std_net_call("udp_bind", &[txt("127.0.0.1:0")])
        .expect("ok");
    let s2 = vm
        .eval_std_net_call("udp_bind", &[txt("127.0.0.1:0")])
        .expect("ok");
    let addr2 = as_text(
        &vm.eval_std_net_call("local_addr", std::slice::from_ref(&s2))
            .expect("ok"),
    )
    .to_owned();

    for (module, send_fn, recv_fn, field, hex) in [
        ("ble", "send_adv", "recv_adv", "frame_hex", "aabb"),
        ("coap", "send_packet", "recv_packet", "packet_hex", "ccdd"),
        (
            "quic",
            "send_datagram",
            "recv_datagram",
            "payload_hex",
            "eeff",
        ),
    ] {
        assert_eq!(
            eval_proto_transport(
                &mut vm.net_state,
                module,
                send_fn,
                &[s1.clone(), txt(&addr2), txt(hex)]
            ),
            Some(Value::Int(2))
        );
        let rec = eval_proto_transport(
            &mut vm.net_state,
            module,
            recv_fn,
            &[s2.clone(), Value::Int(64)],
        )
        .expect("ok");
        assert_eq!(as_text(rec_field(&rec, field)), hex);
        assert!(!as_text(rec_field(&rec, "addr")).is_empty());
    }
    assert!(is_err(
        &eval_proto_transport(
            &mut vm.net_state,
            "wifi",
            "send_frame",
            &[s1, txt(&addr2), txt("zz")]
        )
        .expect("ok")
    ));
    assert!(is_err(
        &eval_proto_transport(
            &mut vm.net_state,
            "wifi",
            "recv_frame",
            &[Value::Int(999), Value::Int(64)]
        )
        .expect("ok")
    ));
}

#[test]
fn proto_transport_mqtt_and_grpc_loopback() {
    let cfg = VmConfig::default();
    let mut vm = Vm::new(&cfg);

    let listener = TcpListener::bind("127.0.0.1:0").expect("ok");
    let laddr = listener.local_addr().expect("ok").to_string();
    let srv = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().expect("ok");
        let mut buf = [0u8; 64];
        let n = std::io::Read::read(&mut s, &mut buf).expect("ok");
        s.write_all(&buf[..n]).expect("ok");
    });
    let conn = vm
        .eval_std_net_call("tcp_connect", &[txt(&laddr), Value::Int(2000)])
        .expect("ok");
    assert_eq!(
        eval_proto_transport(
            &mut vm.net_state,
            "mqtt",
            "send_frame",
            &[conn.clone(), txt("1002")]
        )
        .expect("ok"),
        Value::Int(2)
    );
    assert_eq!(
        eval_proto_transport(
            &mut vm.net_state,
            "mqtt",
            "recv_frame",
            &[conn, Value::Int(16)]
        )
        .expect("ok"),
        txt("1002")
    );
    srv.join().expect("ok");
}

#[test]
fn proto_transport_grpc_loopback_and_errors() {
    let cfg = VmConfig::default();
    let mut vm = Vm::new(&cfg);
    let listener2 = TcpListener::bind("127.0.0.1:0").expect("ok");
    let laddr2 = listener2.local_addr().expect("ok").to_string();
    let srv2 = std::thread::spawn(move || {
        let (mut s, _) = listener2.accept().expect("ok");
        let mut b1 = [0u8; 7];
        std::io::Read::read_exact(&mut s, &mut b1).expect("ok");
        s.write_all(&b1).expect("ok");
        s.write_all(&[0, 0, 0, 0, 0]).expect("ok");
        s.write_all(&[2, 0, 0, 0, 0]).expect("ok");
        s.write_all(&[0, 0x01, 0x00, 0x00, 0x00]).expect("ok");
    });
    let gconn = vm
        .eval_std_net_call("tcp_connect", &[txt(&laddr2), Value::Int(2000)])
        .expect("ok");
    assert_eq!(
        eval_proto_transport(
            &mut vm.net_state,
            "grpc",
            "send_frame",
            &[gconn.clone(), txt("cafe"), Value::Bool(true)]
        )
        .expect("ok"),
        Value::Int(7)
    );
    let g1 = eval_proto_transport(
        &mut vm.net_state,
        "grpc",
        "recv_frame",
        std::slice::from_ref(&gconn),
    )
    .expect("ok");
    assert_eq!(
        (
            rec_field(&g1, "compressed"),
            rec_field(&g1, "length"),
            as_text(rec_field(&g1, "payload_hex"))
        ),
        (&Value::Bool(true), &Value::Int(2), "cafe")
    );
    let g2 = eval_proto_transport(
        &mut vm.net_state,
        "grpc",
        "recv_frame",
        std::slice::from_ref(&gconn),
    )
    .expect("ok");
    assert_eq!(
        (
            rec_field(&g2, "length"),
            as_text(rec_field(&g2, "payload_hex"))
        ),
        (&Value::Int(0), "")
    );
    assert!(is_err(
        &eval_proto_transport(
            &mut vm.net_state,
            "grpc",
            "recv_frame",
            std::slice::from_ref(&gconn)
        )
        .expect("ok")
    ));
    assert!(is_err(
        &eval_proto_transport(&mut vm.net_state, "grpc", "recv_frame", &[gconn]).expect("ok")
    ));
    srv2.join().expect("ok");
}

#[test]
fn proto_transport_error_paths() {
    let mut empty = NetState::default();
    assert!(is_err(
        &eval_proto_transport(
            &mut empty,
            "mqtt",
            "send_frame",
            &[Value::Int(1), txt("zz")]
        )
        .expect("ok")
    ));
    assert!(is_err(
        &eval_proto_transport(
            &mut empty,
            "grpc",
            "send_frame",
            &[Value::Int(1), txt("zz"), Value::Bool(false)]
        )
        .expect("ok")
    ));
    assert!(is_err(
        &eval_proto_transport(&mut empty, "grpc", "recv_frame", &[Value::Int(1)]).expect("ok")
    ));
    assert_eq!(eval_proto_transport(&mut empty, "other", "fn", &[]), None);
}
