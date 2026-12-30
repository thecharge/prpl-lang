//! Comprehensive unit tests for `protocols_net.rs`, `protocols_device.rs`, and `rpc_frame.rs`.

use super::protocols_device::{
    hid_checksum, hid_decode_report, hid_encode_report, hid_parse_descriptor, ram_align_up,
    ram_dma_checksum, ram_pool_layout, sdio_block_crc16, sdio_crc7, sdio_decode_cmd,
    sdio_encode_cmd, usb_crc5, usb_crc16, usb_decode_setup, usb_encode_setup,
};
use super::protocols_net::{
    ble_decode_adv, ble_encode_adv, coap_decode_packet, coap_encode_packet, grpc_decode_frame,
    grpc_encode_frame, mqtt_decode_publish, mqtt_encode_connect, mqtt_encode_publish,
    quic_decode_varint, quic_encode_initial_header, quic_encode_varint, wifi_validate_ssid,
    wifi_wpa2_pmk_hex,
};
use super::rpc_frame::{
    rpc_decode_frame, rpc_encode_frame, rpc_new_traceparent, rpc_validate_traceparent,
};

#[test]
fn ble_adv_encode_decode_and_errors() {
    let p1 = ble_decode_adv(&ble_encode_adv("Sensor", "180f", 0x06).expect("ok")).expect("ok");
    assert_eq!(
        (
            p1.flags,
            p1.service_uuid_hex.as_str(),
            p1.name.as_str(),
            p1.ad_count
        ),
        (0x06, "180f", "Sensor", 3)
    );

    let uuid128 = "00112233445566778899aabbccddeeff";
    let p2 = ble_decode_adv(&ble_encode_adv("", uuid128, 0x02).expect("ok")).expect("ok");
    assert_eq!(
        (
            p2.flags,
            p2.service_uuid_hex.as_str(),
            p2.name.as_str(),
            p2.ad_count
        ),
        (0x02, uuid128, "", 2)
    );

    let p3 = ble_decode_adv("020105040841424302ff99").expect("ok");
    assert_eq!((p3.flags, p3.name.as_str(), p3.ad_count), (5, "ABC", 3));

    let long_name = "x".repeat(251);
    for (name, uuid, fl) in [
        ("a", "", -1i64),
        ("a", "", 256),
        ("a", "010203", 0),
        ("a", "zz", 0),
        (long_name.as_str(), "", 0),
    ] {
        assert!(ble_encode_adv(name, uuid, fl).is_err());
    }
    assert!(ble_encode_adv(&"x".repeat(250), "", 0).is_ok());
    for bad in ["", "zz", "00", "0501", "0209ff"] {
        assert!(ble_decode_adv(bad).is_err());
    }
}

#[test]
fn wifi_ssid_and_ieee_80211i_wpa2_pmk_vector() {
    assert!(wifi_validate_ssid("a") && wifi_validate_ssid(&"a".repeat(32)));
    assert!(
        !wifi_validate_ssid("")
            && !wifi_validate_ssid(&"a".repeat(33))
            && !wifi_validate_ssid("ab\0cd")
    );

    let pmk = wifi_wpa2_pmk_hex("password", "IEEE").expect("ok");
    assert_eq!(
        pmk,
        "f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e"
    );
    assert!(wifi_wpa2_pmk_hex("short", "IEEE").is_err());
    assert!(wifi_wpa2_pmk_hex(&"a".repeat(64), "IEEE").is_err());
    assert!(wifi_wpa2_pmk_hex("password", "").is_err());
}

#[test]
fn mqtt_connect_publish_varint_and_errors() {
    assert_eq!(
        mqtt_encode_connect("client1", 60).expect("ok"),
        "101300044d5154540402003c0007636c69656e7431"
    );
    assert!(mqtt_encode_connect("c", -1).is_err() && mqtt_encode_connect("c", 70_000).is_err());

    let d0 = mqtt_decode_publish(&mqtt_encode_publish("t/1", "hello", 0).expect("ok")).expect("ok");
    assert_eq!(
        (d0.topic.as_str(), d0.payload.as_str(), d0.qos, d0.packet_id),
        ("t/1", "hello", 0, 0)
    );

    let big_pay = "A".repeat(200);
    let d1 = mqtt_decode_publish(&mqtt_encode_publish("sensor/data", &big_pay, 1).expect("ok"))
        .expect("ok");
    assert_eq!(
        (d1.topic.as_str(), d1.payload.as_str(), d1.qos, d1.packet_id),
        ("sensor/data", big_pay.as_str(), 1, 1)
    );

    let d2 = mqtt_decode_publish(&mqtt_encode_publish("x", "", 2).expect("ok")).expect("ok");
    assert_eq!((d2.qos, d2.packet_id), (2, 1));

    for (t, q) in [("", 0i64), ("a", -1), ("a", 3)] {
        assert!(mqtt_encode_publish(t, "x", q).is_err());
    }
    for bad in [
        "10020000",
        "36020000",
        "30",
        "30ffffffff",
        "3005000161",
        "300100",
        "3003000561",
        "3203000161",
    ] {
        assert!(mqtt_decode_publish(bad).is_err());
    }
}

#[test]
fn coap_encode_decode_extended_options_and_errors() {
    let p1 = coap_decode_packet(&coap_encode_packet(0, 1, 0x1234, "a/b", "hi").expect("ok"))
        .expect("ok");
    assert_eq!(
        (
            p1.msg_type,
            p1.code,
            p1.msg_id,
            p1.path.as_str(),
            p1.payload.as_str()
        ),
        (0, 1, 0x1234, "a/b", "hi")
    );

    let path_long = format!("{}/{}", "s".repeat(20), "q".repeat(280));
    let p2 = coap_decode_packet(&coap_encode_packet(2, 69, 99, &path_long, "").expect("ok"))
        .expect("ok");
    assert_eq!(
        (
            p2.msg_type,
            p2.code,
            p2.msg_id,
            p2.path.as_str(),
            p2.payload.as_str()
        ),
        (2, 69, 99, path_long.as_str(), "")
    );

    for (mt, code, mid) in [(-1i64, 1i64, 0i64), (4, 1, 0), (0, 256, 0), (0, 1, 70_000)] {
        assert!(coap_encode_packet(mt, code, mid, "", "").is_err());
    }
    for bad in [
        "00010001",
        "49010001",
        "44010001",
        "40010001f0",
        "40010001d0",
        "40010001e000",
        "40010001b561",
    ] {
        assert!(coap_decode_packet(bad).is_err());
    }
}

#[test]
fn quic_varint_boundaries_header_and_grpc() {
    for (v, expected_bytes) in [
        (0i64, 1),
        (63, 1),
        (64, 2),
        (16_383, 2),
        (16_384, 4),
        (1_073_741_823, 4),
        (1_073_741_824, 8),
        ((1i64 << 62) - 1, 8),
    ] {
        let dec = quic_decode_varint(&quic_encode_varint(v).expect("ok")).expect("ok");
        assert_eq!((dec.value, dec.bytes_read), (v, expected_bytes));
    }
    assert!(quic_encode_varint(-1).is_err() && quic_encode_varint(1i64 << 62).is_err());
    assert!(quic_decode_varint("").is_err() && quic_decode_varint("40").is_err());

    assert_eq!(
        quic_encode_initial_header(1, "0102", "030405").expect("ok"),
        "c00000000102010203030405"
    );
    assert!(quic_encode_initial_header(-1, "", "").is_err());
    assert!(quic_encode_initial_header(1, &"aa".repeat(21), "").is_err());
    assert!(quic_encode_initial_header(1, "", &"bb".repeat(21)).is_err());

    let gf = grpc_encode_frame("deadbeef", true).expect("ok");
    assert_eq!(gf, "0100000004deadbeef");
    let gd = grpc_decode_frame(&gf).expect("ok");
    assert_eq!(
        (gd.compressed, gd.length, gd.payload_hex.as_str()),
        (true, 4, "deadbeef")
    );
    let gd0 = grpc_decode_frame(&grpc_encode_frame("", false).expect("ok")).expect("ok");
    assert_eq!((gd0.compressed, gd0.length), (false, 0));
    for bad in ["00000000", "0200000000", "0000000002aa"] {
        assert!(grpc_decode_frame(bad).is_err());
    }
}

#[test]
fn hid_and_usb_protocols() {
    assert_eq!(hid_checksum("010204").expect("ok"), 7);
    assert!(hid_checksum("zz").is_err());
    let hdec = hid_decode_report(&hid_encode_report(3, "aabb").expect("ok")).expect("ok");
    assert_eq!(
        (
            hdec.report_id,
            hdec.payload_hex.as_str(),
            hdec.checksum,
            hdec.valid
        ),
        (3, "aabb", 3 ^ 0xaa ^ 0xbb, true)
    );
    assert!(hid_encode_report(-1, "").is_err() && hid_encode_report(256, "").is_err());
    assert!(hid_decode_report("01").is_err() && hid_decode_report("03aabb00").is_err());

    let hd = hid_parse_descriptor("0501090606020075089504fe02aa11220701020304").expect("ok");
    assert_eq!(
        (
            hd.usage_page,
            hd.usage,
            hd.report_size,
            hd.report_count,
            hd.item_count
        ),
        (1, 6, 8, 4, 7)
    );
    for bad in ["", "fe", "fe05aa11", "05"] {
        assert!(hid_parse_descriptor(bad).is_err());
    }

    let upkt = usb_encode_setup(0x80, 6, 0x0100, 0x0409, 18).expect("ok");
    assert_eq!(upkt, "8006000109041200");
    let udec = usb_decode_setup(&upkt).expect("ok");
    assert_eq!(
        (
            udec.bm_request_type,
            udec.b_request,
            udec.w_value,
            udec.w_index,
            udec.w_length
        ),
        (0x80, 6, 0x0100, 0x0409, 18)
    );
    assert!(usb_encode_setup(-1, 0, 0, 0, 0).is_err() && usb_decode_setup("8006").is_err());
    assert_eq!(
        (usb_crc5(0x705).expect("ok"), usb_crc5(0x15).expect("ok")),
        (1, 6)
    );
    assert!(usb_crc5(-1).is_err() && usb_crc5(0x800).is_err());
    assert_eq!(usb_crc16("01020304").expect("ok"), 0xD45E);
}

#[test]
fn sdio_and_ram_protocols() {
    let cmd0 = sdio_encode_cmd(0, 0).expect("ok");
    assert_eq!(
        (cmd0.as_str(), sdio_crc7("4000000000").expect("ok")),
        ("400000000095", 0x4A)
    );
    let sdec = sdio_decode_cmd(&cmd0).expect("ok");
    assert_eq!(
        (sdec.cmd_index, sdec.arg, sdec.crc7, sdec.valid),
        (0, 0, 0x4A, true)
    );
    for (c, a) in [(-1, 0), (64, 0), (0, -1)] {
        assert!(sdio_encode_cmd(c, a).is_err());
    }
    for bad in ["400000000094", "800000000095", "400000000097"] {
        assert!(sdio_decode_cmd(bad).is_err());
    }
    assert_eq!(sdio_block_crc16("313233343536373839").expect("ok"), 0x31C3);
}

#[test]
fn ram_protocols() {
    for (sz, al, want) in [(0, 16, 0), (1, 16, 16), (16, 16, 16)] {
        assert_eq!(ram_align_up(sz, al).expect("ok"), want);
    }
    for (sz, al) in [(-1, 8), (8, 0), (8, 6), (i64::MAX, 16)] {
        assert!(ram_align_up(sz, al).is_err());
    }
    let lay = ram_pool_layout(10, 4, 16).expect("ok");
    assert_eq!(
        (
            lay.stride,
            lay.count,
            lay.total_bytes,
            lay.align,
            lay.waste_per_block
        ),
        (16, 4, 64, 16, 6)
    );
    for (bs, cnt, al) in [(0, 4, 8), (8, -1, 8), (16, i64::MAX, 16)] {
        assert!(ram_pool_layout(bs, cnt, al).is_err());
    }
    assert_eq!(
        ram_dma_checksum("313233343536373839").expect("ok"),
        0xCBF4_3926
    );
}

#[test]
fn rpc_frame_and_traceparent_roundtrip_and_errors() {
    let tid = "4bf92f3577b34da6a3ce929d0e0e4736";
    let sid = "00f067aa0ba902b7";
    let tp = rpc_new_traceparent(tid, sid).expect("ok");
    assert_eq!(tp, format!("00-{tid}-{sid}-01"));
    assert!(rpc_validate_traceparent(&tp));
    for bad in [
        "01-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
        "00-00000000000000000000000000000000-00f067aa0ba902b7-01",
        "00-4bf92f3577b34da6a3ce929d0e0e4736-0000000000000000-01",
        "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-zz",
    ] {
        assert!(!rpc_validate_traceparent(bad));
    }
    assert!(
        rpc_new_traceparent(&"0".repeat(32), sid).is_err()
            && rpc_new_traceparent(tid, "short").is_err()
    );

    let frame = rpc_encode_frame(42, "svc.echo", &tp, "deadbeef").expect("ok");
    let dec = rpc_decode_frame(&frame).expect("ok");
    assert_eq!(
        (
            dec.req_id,
            dec.flags,
            dec.method.as_str(),
            dec.traceparent.as_str(),
            dec.payload_hex.as_str()
        ),
        (42, 0, "svc.echo", tp.as_str(), "deadbeef")
    );
    assert!(dec.crc32 > 0);

    let d2 = rpc_decode_frame(&rpc_encode_frame(0, "m", "", "").expect("ok")).expect("ok");
    assert_eq!(
        (d2.req_id, d2.traceparent.as_str(), d2.payload_hex.as_str()),
        (0, "", "")
    );

    for (id, m, t, p) in [
        (-1, "m", "", ""),
        (1, "", "", ""),
        (1, "m", "bad-tp", ""),
        (1, "m", "", "zz"),
    ] {
        assert!(rpc_encode_frame(id, m, t, p).is_err());
    }
    let mut bad_crc = frame.clone();
    let last = bad_crc.pop().expect("ok");
    bad_crc.push(if last == '0' { '1' } else { '0' });
    let mut bad_magic = frame;
    bad_magic.replace_range(0..2, "00");
    for bad in ["zz", "50525043", bad_crc.as_str(), bad_magic.as_str()] {
        assert!(rpc_decode_frame(bad).is_err());
    }
}
