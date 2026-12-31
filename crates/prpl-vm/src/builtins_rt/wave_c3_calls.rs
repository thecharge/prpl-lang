//! VM dispatchers for Wave C3 protocol and RPC modules (`Tasks 19.6`, `19.7`, `19.9`):
//! `std/hid`, `std/usb`, `std/sdio`, `std/ram`, `std/ble`, `std/wifi`,
//! `std/mqtt`, `std/coap`, `std/quic`, `std/grpc`, and `std/rpc`.

use crate::eval::{as_i64, validation_err};
use crate::value::{Value, show_value};
use indexmap::IndexMap;
use prpl_stdlib::crypto::{from_hex, to_hex};
use prpl_stdlib::pure_modules::{
    pqc_lattice as pqc, protocols_device as dev, protocols_net as net, rpc_frame as rpc,
};

fn s_arg(args: &[Value], i: usize) -> String {
    args.get(i).map_or_else(String::new, show_value)
}

fn b_arg(args: &[Value], i: usize) -> bool {
    matches!(args.get(i), Some(Value::Bool(true)))
}

fn text_res(res: Result<String, &'static str>) -> Value {
    match res {
        Ok(s) => Value::Text(s),
        Err(msg) => validation_err("", msg),
    }
}

fn int_res(res: Result<i64, &'static str>) -> Value {
    match res {
        Ok(n) => Value::Int(n),
        Err(msg) => validation_err("", msg),
    }
}

fn eval_std_hid_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "encode_report" => Some(text_res(dev::hid_encode_report(
            as_i64(args.first()),
            &s_arg(args, 1),
        ))),
        "decode_report" => Some(match dev::hid_decode_report(&s_arg(args, 0)) {
            Ok(r) => {
                let mut rec = IndexMap::new();
                rec.insert("report_id".to_owned(), Value::Int(r.report_id));
                rec.insert("payload_hex".to_owned(), Value::Text(r.payload_hex));
                rec.insert("checksum".to_owned(), Value::Int(r.checksum));
                rec.insert("valid".to_owned(), Value::Bool(r.valid));
                Value::Record(rec)
            }
            Err(msg) => validation_err("", msg),
        }),
        "parse_descriptor" => Some(match dev::hid_parse_descriptor(&s_arg(args, 0)) {
            Ok(d) => {
                let mut rec = IndexMap::new();
                rec.insert("usage_page".to_owned(), Value::Int(d.usage_page));
                rec.insert("usage".to_owned(), Value::Int(d.usage));
                rec.insert("report_size".to_owned(), Value::Int(d.report_size));
                rec.insert("report_count".to_owned(), Value::Int(d.report_count));
                rec.insert("item_count".to_owned(), Value::Int(d.item_count));
                Value::Record(rec)
            }
            Err(msg) => validation_err("", msg),
        }),
        "checksum" => Some(int_res(dev::hid_checksum(&s_arg(args, 0)))),
        _ => None,
    }
}

fn eval_std_usb_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "encode_setup" => Some(text_res(dev::usb_encode_setup(
            as_i64(args.first()),
            as_i64(args.get(1)),
            as_i64(args.get(2)),
            as_i64(args.get(3)),
            as_i64(args.get(4)),
        ))),
        "decode_setup" => Some(match dev::usb_decode_setup(&s_arg(args, 0)) {
            Ok(p) => {
                let mut rec = IndexMap::new();
                rec.insert("bm_request_type".to_owned(), Value::Int(p.bm_request_type));
                rec.insert("b_request".to_owned(), Value::Int(p.b_request));
                rec.insert("w_value".to_owned(), Value::Int(p.w_value));
                rec.insert("w_index".to_owned(), Value::Int(p.w_index));
                rec.insert("w_length".to_owned(), Value::Int(p.w_length));
                Value::Record(rec)
            }
            Err(msg) => validation_err("", msg),
        }),
        "crc5" => Some(int_res(dev::usb_crc5(as_i64(args.first())))),
        "crc16" => Some(int_res(dev::usb_crc16(&s_arg(args, 0)))),
        _ => None,
    }
}

fn eval_std_sdio_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "encode_cmd" => Some(text_res(dev::sdio_encode_cmd(
            as_i64(args.first()),
            as_i64(args.get(1)),
        ))),
        "decode_cmd" => Some(match dev::sdio_decode_cmd(&s_arg(args, 0)) {
            Ok(c) => {
                let mut rec = IndexMap::new();
                rec.insert("cmd_index".to_owned(), Value::Int(c.cmd_index));
                rec.insert("arg".to_owned(), Value::Int(c.arg));
                rec.insert("crc7".to_owned(), Value::Int(c.crc7));
                rec.insert("valid".to_owned(), Value::Bool(c.valid));
                Value::Record(rec)
            }
            Err(msg) => validation_err("", msg),
        }),
        "crc7" => Some(int_res(dev::sdio_crc7(&s_arg(args, 0)))),
        "block_crc16" => Some(int_res(dev::sdio_block_crc16(&s_arg(args, 0)))),
        _ => None,
    }
}

fn eval_std_ram_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "align_up" => Some(int_res(dev::ram_align_up(
            as_i64(args.first()),
            as_i64(args.get(1)),
        ))),
        "pool_layout" => Some(
            match dev::ram_pool_layout(
                as_i64(args.first()),
                as_i64(args.get(1)),
                as_i64(args.get(2)),
            ) {
                Ok(l) => {
                    let mut rec = IndexMap::new();
                    rec.insert("stride".to_owned(), Value::Int(l.stride));
                    rec.insert("count".to_owned(), Value::Int(l.count));
                    rec.insert("total_bytes".to_owned(), Value::Int(l.total_bytes));
                    rec.insert("align".to_owned(), Value::Int(l.align));
                    rec.insert("waste_per_block".to_owned(), Value::Int(l.waste_per_block));
                    Value::Record(rec)
                }
                Err(msg) => validation_err("", msg),
            },
        ),
        "dma_checksum" => Some(int_res(dev::ram_dma_checksum(&s_arg(args, 0)))),
        _ => None,
    }
}

fn eval_std_ble_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "encode_adv" => Some(text_res(net::ble_encode_adv(
            &s_arg(args, 0),
            &s_arg(args, 1),
            as_i64(args.get(2)),
        ))),
        "decode_adv" => Some(match net::ble_decode_adv(&s_arg(args, 0)) {
            Ok(p) => {
                let mut rec = IndexMap::new();
                rec.insert("name".to_owned(), Value::Text(p.name));
                rec.insert(
                    "service_uuid_hex".to_owned(),
                    Value::Text(p.service_uuid_hex),
                );
                rec.insert("flags".to_owned(), Value::Int(p.flags));
                rec.insert("ad_count".to_owned(), Value::Int(p.ad_count));
                Value::Record(rec)
            }
            Err(msg) => validation_err("", msg),
        }),
        _ => None,
    }
}

fn eval_std_wifi_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "wpa2_pmk_hex" => Some(text_res(net::wifi_wpa2_pmk_hex(
            &s_arg(args, 0),
            &s_arg(args, 1),
        ))),
        "validate_ssid" => Some(Value::Bool(net::wifi_validate_ssid(&s_arg(args, 0)))),
        _ => None,
    }
}

fn eval_std_mqtt_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "encode_connect" => Some(text_res(net::mqtt_encode_connect(
            &s_arg(args, 0),
            as_i64(args.get(1)),
        ))),
        "encode_publish" => Some(text_res(net::mqtt_encode_publish(
            &s_arg(args, 0),
            &s_arg(args, 1),
            as_i64(args.get(2)),
        ))),
        "decode_publish" => Some(match net::mqtt_decode_publish(&s_arg(args, 0)) {
            Ok(p) => {
                let mut rec = IndexMap::new();
                rec.insert("topic".to_owned(), Value::Text(p.topic));
                rec.insert("payload".to_owned(), Value::Text(p.payload));
                rec.insert("qos".to_owned(), Value::Int(p.qos));
                rec.insert("packet_id".to_owned(), Value::Int(p.packet_id));
                Value::Record(rec)
            }
            Err(msg) => validation_err("", msg),
        }),
        _ => None,
    }
}

fn eval_std_coap_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "encode_packet" => Some(text_res(net::coap_encode_packet(
            as_i64(args.first()),
            as_i64(args.get(1)),
            as_i64(args.get(2)),
            &s_arg(args, 3),
            &s_arg(args, 4),
        ))),
        "decode_packet" => Some(match net::coap_decode_packet(&s_arg(args, 0)) {
            Ok(p) => {
                let mut rec = IndexMap::new();
                rec.insert("msg_type".to_owned(), Value::Int(p.msg_type));
                rec.insert("code".to_owned(), Value::Int(p.code));
                rec.insert("msg_id".to_owned(), Value::Int(p.msg_id));
                rec.insert("path".to_owned(), Value::Text(p.path));
                rec.insert("payload".to_owned(), Value::Text(p.payload));
                Value::Record(rec)
            }
            Err(msg) => validation_err("", msg),
        }),
        _ => None,
    }
}

fn eval_std_quic_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "encode_varint" => Some(text_res(net::quic_encode_varint(as_i64(args.first())))),
        "decode_varint" => Some(match net::quic_decode_varint(&s_arg(args, 0)) {
            Ok(v) => {
                let mut rec = IndexMap::new();
                rec.insert("value".to_owned(), Value::Int(v.value));
                rec.insert("bytes_read".to_owned(), Value::Int(v.bytes_read));
                Value::Record(rec)
            }
            Err(msg) => validation_err("", msg),
        }),
        "encode_initial_header" => Some(text_res(net::quic_encode_initial_header(
            as_i64(args.first()),
            &s_arg(args, 1),
            &s_arg(args, 2),
        ))),
        _ => None,
    }
}

fn eval_std_grpc_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "encode_frame" => Some(text_res(net::grpc_encode_frame(
            &s_arg(args, 0),
            b_arg(args, 1),
        ))),
        "decode_frame" => Some(match net::grpc_decode_frame(&s_arg(args, 0)) {
            Ok(f) => {
                let mut rec = IndexMap::new();
                rec.insert("compressed".to_owned(), Value::Bool(f.compressed));
                rec.insert("length".to_owned(), Value::Int(f.length));
                rec.insert("payload_hex".to_owned(), Value::Text(f.payload_hex));
                Value::Record(rec)
            }
            Err(msg) => validation_err("", msg),
        }),
        _ => None,
    }
}

fn eval_std_rpc_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "encode_frame" => Some(text_res(rpc::rpc_encode_frame(
            as_i64(args.first()),
            &s_arg(args, 1),
            &s_arg(args, 2),
            &s_arg(args, 3),
        ))),
        "decode_frame" => Some(match rpc::rpc_decode_frame(&s_arg(args, 0)) {
            Ok(f) => {
                let mut rec = IndexMap::new();
                rec.insert("req_id".to_owned(), Value::Int(f.req_id));
                rec.insert("flags".to_owned(), Value::Int(f.flags));
                rec.insert("method".to_owned(), Value::Text(f.method));
                rec.insert("traceparent".to_owned(), Value::Text(f.traceparent));
                rec.insert("payload_hex".to_owned(), Value::Text(f.payload_hex));
                rec.insert("crc32".to_owned(), Value::Int(f.crc32));
                Value::Record(rec)
            }
            Err(msg) => validation_err("", msg),
        }),
        "new_traceparent" => Some(text_res(rpc::rpc_new_traceparent(
            &s_arg(args, 0),
            &s_arg(args, 1),
        ))),
        "validate_traceparent" => Some(Value::Bool(rpc::rpc_validate_traceparent(&s_arg(args, 0)))),
        _ => None,
    }
}

fn pqc_hex_arr<const N: usize>(s: &str) -> Option<[u8; N]> {
    let raw = from_hex(s)?;
    raw.try_into().ok()
}

fn eval_pqc_hash(func: &str, args: &[Value]) -> Option<Value> {
    let a0 = s_arg(args, 0);
    let Some(raw) = from_hex(&a0) else {
        return Some(validation_err("", prpl_diag::stdlib::PROTO_INVALID_HEX));
    };
    match func {
        "sha3_256" => Some(Value::Text(to_hex(&pqc::sha3_256(&raw)))),
        "sha3_512" => Some(Value::Text(to_hex(&pqc::sha3_512(&raw)))),
        "shake128" | "shake256" => {
            let n = as_i64(args.get(1));
            if !(0..=65536).contains(&n) {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            }
            let out_len = usize::try_from(n).unwrap_or(0);
            let out = if func == "shake128" {
                pqc::shake128(&raw, out_len)
            } else {
                pqc::shake256(&raw, out_len)
            };
            Some(Value::Text(to_hex(&out)))
        }
        _ => None,
    }
}

fn pqc_pair_rec(k1: &str, v1: &[u8], k2: &str, v2: &[u8]) -> Value {
    let mut rec = IndexMap::new();
    rec.insert(k1.to_owned(), Value::Text(to_hex(v1)));
    rec.insert(k2.to_owned(), Value::Text(to_hex(v2)));
    Value::Record(rec)
}

fn eval_pqc_kem(func: &str, args: &[Value]) -> Option<Value> {
    let (a0, a1) = (s_arg(args, 0), s_arg(args, 1));
    match func {
        "mlkem768_keygen" | "mlkem1024_keygen" => {
            let (Some(d), Some(z)) = (pqc_hex_arr::<32>(&a0), pqc_hex_arr::<32>(&a1)) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            let (ek, dk) = if func == "mlkem768_keygen" {
                pqc::mlkem768_keygen(&d, &z)
            } else {
                pqc::mlkem1024_keygen(&d, &z)
            };
            Some(pqc_pair_rec("ek", &ek, "dk", &dk))
        }
        "mlkem768_encaps" | "mlkem1024_encaps" => {
            let (Some(ek), Some(m)) = (from_hex(&a0), pqc_hex_arr::<32>(&a1)) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            let res = if func == "mlkem768_encaps" {
                pqc::mlkem768_encaps(&ek, &m)
            } else {
                pqc::mlkem1024_encaps(&ek, &m)
            };
            Some(match res {
                Ok((ct, ss)) => pqc_pair_rec("ct", &ct, "ss", &ss),
                Err(msg) => validation_err("", msg),
            })
        }
        "mlkem768_decaps" | "mlkem1024_decaps" => {
            let (Some(dk), Some(ct)) = (from_hex(&a0), from_hex(&a1)) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            let res = if func == "mlkem768_decaps" {
                pqc::mlkem768_decaps(&dk, &ct)
            } else {
                pqc::mlkem1024_decaps(&dk, &ct)
            };
            Some(match res {
                Ok(ss) => Value::Text(to_hex(&ss)),
                Err(msg) => validation_err("", msg),
            })
        }
        _ => eval_pqc_hybrid_kem(func, args),
    }
}

fn eval_pqc_hybrid_kem(func: &str, args: &[Value]) -> Option<Value> {
    let (a0, a1, a2) = (s_arg(args, 0), s_arg(args, 1), s_arg(args, 2));
    match func {
        "x25519_mlkem768_keygen" => {
            let (Some(d), Some(z), Some(x)) = (
                pqc_hex_arr::<32>(&a0),
                pqc_hex_arr::<32>(&a1),
                pqc_hex_arr::<32>(&a2),
            ) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            let (ek, dk) = pqc::x25519_mlkem768_keygen(&d, &z, &x);
            Some(pqc_pair_rec("ek", &ek, "dk", &dk))
        }
        "x25519_mlkem768_encaps" => {
            let (Some(ek), Some(m), Some(eph)) = (
                from_hex(&a0),
                pqc_hex_arr::<32>(&a1),
                pqc_hex_arr::<32>(&a2),
            ) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(match pqc::x25519_mlkem768_encaps(&ek, &m, &eph) {
                Ok((ct, ss)) => pqc_pair_rec("ct", &ct, "ss", &ss),
                Err(msg) => validation_err("", msg),
            })
        }
        "x25519_mlkem768_decaps" => {
            let (Some(dk), Some(ct)) = (from_hex(&a0), from_hex(&a1)) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(match pqc::x25519_mlkem768_decaps(&dk, &ct) {
                Ok(ss) => Value::Text(to_hex(&ss)),
                Err(msg) => validation_err("", msg),
            })
        }
        "p384_mlkem1024_combine" => {
            let (Some(spq), Some(sp384), Some(ctpq), Some(ctp384), Some(pkp384)) = (
                pqc_hex_arr::<32>(&a0),
                pqc_hex_arr::<48>(&a1),
                from_hex(&a2),
                from_hex(&s_arg(args, 3)),
                from_hex(&s_arg(args, 4)),
            ) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(
                match pqc::p384_mlkem1024_combine(&spq, &sp384, &ctpq, &ctp384, &pkp384) {
                    Ok(ss) => Value::Text(to_hex(&ss)),
                    Err(msg) => validation_err("", msg),
                },
            )
        }
        _ => None,
    }
}

fn eval_pqc_dsa(func: &str, args: &[Value]) -> Option<Value> {
    let (a0, a1) = (s_arg(args, 0), s_arg(args, 1));
    match func {
        "mldsa65_keygen" | "mldsa87_keygen" => {
            let Some(seed) = pqc_hex_arr::<32>(&a0) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            let (pk, sk) = if func == "mldsa65_keygen" {
                pqc::mldsa65_keygen(&seed)
            } else {
                pqc::mldsa87_keygen(&seed)
            };
            Some(pqc_pair_rec("pk", &pk, "sk", &sk))
        }
        "mldsa65_sign" | "mldsa87_sign" => {
            let Some(sk) = from_hex(&a0) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            let ctx = s_arg(args, 2);
            let res = if func == "mldsa65_sign" {
                pqc::mldsa65_sign_ctx(&sk, a1.as_bytes(), ctx.as_bytes())
            } else {
                pqc::mldsa87_sign_ctx(&sk, a1.as_bytes(), ctx.as_bytes())
            };
            Some(match res {
                Ok(sig) => Value::Text(to_hex(&sig)),
                Err(msg) => validation_err("", msg),
            })
        }
        "mldsa65_verify" | "mldsa87_verify" => {
            let (a2, ctx) = (s_arg(args, 2), s_arg(args, 3));
            let (Some(pk), Some(sig)) = (from_hex(&a0), from_hex(&a2)) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            let ok = if func == "mldsa65_verify" {
                pqc::mldsa65_verify_ctx(&pk, a1.as_bytes(), ctx.as_bytes(), &sig)
            } else {
                pqc::mldsa87_verify_ctx(&pk, a1.as_bytes(), ctx.as_bytes(), &sig)
            };
            Some(Value::Bool(ok))
        }
        _ => None,
    }
}

fn eval_pqc_slh(func: &str, args: &[Value]) -> Option<Value> {
    let (a0, a1, a2) = (s_arg(args, 0), s_arg(args, 1), s_arg(args, 2));
    match func {
        "slh_dsa_keygen" => {
            let (Some(s1), Some(s2), Some(s3)) = (
                pqc_hex_arr::<16>(&a0),
                pqc_hex_arr::<16>(&a1),
                pqc_hex_arr::<16>(&a2),
            ) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            let (pk, sk) = pqc::slh_dsa_128f_keygen(&s1, &s2, &s3);
            Some(pqc_pair_rec("pk", &pk, "sk", &sk))
        }
        "slh_dsa_sign" => {
            let Some(sk) = pqc_hex_arr::<64>(&a0) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(Value::Text(to_hex(&pqc::slh_dsa_128f_sign(
                &sk,
                a1.as_bytes(),
            ))))
        }
        "slh_dsa_verify" => {
            let (Some(pk), Some(sig)) = (pqc_hex_arr::<32>(&a0), from_hex(&a2)) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(Value::Bool(pqc::slh_dsa_128f_verify(
                &pk,
                a1.as_bytes(),
                &sig,
            )))
        }
        "slh_dsa_256f_keygen" => {
            let (Some(s1), Some(s2), Some(s3)) = (
                pqc_hex_arr::<32>(&a0),
                pqc_hex_arr::<32>(&a1),
                pqc_hex_arr::<32>(&a2),
            ) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            let (pk, sk) = pqc::slh_dsa_256f_keygen(&s1, &s2, &s3);
            Some(pqc_pair_rec("pk", &pk, "sk", &sk))
        }
        "slh_dsa_256f_sign" => {
            let Some(sk) = pqc_hex_arr::<128>(&a0) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(Value::Text(to_hex(&pqc::slh_dsa_256f_sign(
                &sk,
                a1.as_bytes(),
            ))))
        }
        "slh_dsa_256f_verify" => {
            let (Some(pk), Some(sig)) = (pqc_hex_arr::<64>(&a0), from_hex(&a2)) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(Value::Bool(pqc::slh_dsa_256f_verify(
                &pk,
                a1.as_bytes(),
                &sig,
            )))
        }
        "lms_sha256_192_verify" => {
            let (Some(pk), Some(sig)) = (from_hex(&a0), from_hex(&a2)) else {
                return Some(validation_err("", prpl_diag::native::INVALID_CRYPTO_LEN));
            };
            Some(Value::Bool(pqc::lms_sha256_192_verify(
                &pk,
                a1.as_bytes(),
                &sig,
            )))
        }
        _ => None,
    }
}

fn eval_std_pqc_call(func: &str, args: &[Value]) -> Option<Value> {
    eval_pqc_hash(func, args)
        .or_else(|| eval_pqc_kem(func, args))
        .or_else(|| eval_pqc_dsa(func, args))
        .or_else(|| eval_pqc_slh(func, args))
}

/// Dispatch Wave C3 protocol, RPC, and PQC module calls.
pub(super) fn eval_std_wave_c3_module(module: &str, func: &str, args: &[Value]) -> Option<Value> {
    match module {
        "hid" => eval_std_hid_call(func, args),
        "usb" => eval_std_usb_call(func, args),
        "sdio" => eval_std_sdio_call(func, args),
        "ram" => eval_std_ram_call(func, args),
        "ble" => eval_std_ble_call(func, args),
        "wifi" => eval_std_wifi_call(func, args),
        "mqtt" => eval_std_mqtt_call(func, args),
        "coap" => eval_std_coap_call(func, args),
        "quic" => eval_std_quic_call(func, args),
        "grpc" => eval_std_grpc_call(func, args),
        "rpc" => eval_std_rpc_call(func, args),
        "pqc" => eval_std_pqc_call(func, args),
        _ => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn proto_net_err(msg: impl Into<String>) -> Value {
    Value::Err {
        kind: "NetError".to_owned(),
        message: msg.into(),
        fields: std::collections::BTreeMap::new(),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn proto_udp_send(net: &super::net_calls::NetState, args: &[Value]) -> Value {
    let sock = as_i64(args.first());
    let addr = s_arg(args, 1);
    let Some(raw) = from_hex(&s_arg(args, 2)) else {
        return proto_net_err("invalid hex frame");
    };
    match net.udp_send_bytes(sock, &addr, &raw) {
        Ok(n) => Value::Int(i64::try_from(n).unwrap_or(0)),
        Err(e) => proto_net_err(e),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn proto_udp_recv(net: &super::net_calls::NetState, args: &[Value], field: &str) -> Value {
    let sock = as_i64(args.first());
    let cap = usize::try_from(as_i64(args.get(1)).clamp(1, 65536)).unwrap_or(65536);
    match net.udp_recv_bytes(sock, cap) {
        Ok((bytes, addr)) => {
            let mut rec = IndexMap::new();
            rec.insert(field.to_owned(), Value::Text(to_hex(&bytes)));
            rec.insert("addr".to_owned(), Value::Text(addr));
            Value::Record(rec)
        }
        Err(e) => proto_net_err(e),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn proto_grpc_send(net: &mut super::net_calls::NetState, args: &[Value]) -> Value {
    let conn = as_i64(args.first());
    let Some(pay) = from_hex(&s_arg(args, 1)) else {
        return proto_net_err("invalid grpc payload hex");
    };
    let comp = b_arg(args, 2);
    let plen = u32::try_from(pay.len()).unwrap_or(0);
    let mut frame = Vec::with_capacity(5 + pay.len());
    frame.push(u8::from(comp));
    frame.extend_from_slice(&plen.to_be_bytes());
    frame.extend_from_slice(&pay);
    match net.write_all_bytes(conn, &frame) {
        Ok(n) => Value::Int(i64::try_from(n).unwrap_or(0)),
        Err(e) => proto_net_err(e),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn proto_grpc_recv(net: &mut super::net_calls::NetState, args: &[Value]) -> Value {
    let conn = as_i64(args.first());
    let hdr = match net.read_exact_bytes(conn, 5) {
        Ok(h) => h,
        Err(e) => return proto_net_err(e),
    };
    if hdr[0] > 1 {
        return proto_net_err("invalid grpc compression flag");
    }
    let plen = u32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]) as usize;
    if plen > 4 * 1024 * 1024 {
        return proto_net_err("grpc frame exceeds limit");
    }
    let pay = if plen == 0 {
        Vec::new()
    } else {
        match net.read_exact_bytes(conn, plen) {
            Ok(p) => p,
            Err(e) => return proto_net_err(e),
        }
    };
    let mut rec = IndexMap::new();
    rec.insert("compressed".to_owned(), Value::Bool(hdr[0] == 1));
    rec.insert(
        "length".to_owned(),
        Value::Int(i64::try_from(plen).unwrap_or(0)),
    );
    rec.insert("payload_hex".to_owned(), Value::Text(to_hex(&pay)));
    Value::Record(rec)
}

/// Dispatch live socket transport hooks for `ble`, `wifi`, `mqtt`, `coap`, `quic`, and `grpc`.
pub(super) fn eval_proto_transport(
    net: &mut super::net_calls::NetState,
    module: &str,
    func: &str,
    args: &[Value],
) -> Option<Value> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (net, module, func, args);
        return None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    match (module, func) {
        ("ble", "send_adv")
        | ("wifi", "send_frame")
        | ("coap", "send_packet")
        | ("quic", "send_datagram") => Some(proto_udp_send(net, args)),
        ("ble", "recv_adv") | ("wifi", "recv_frame") => {
            Some(proto_udp_recv(net, args, "frame_hex"))
        }
        ("coap", "recv_packet") => Some(proto_udp_recv(net, args, "packet_hex")),
        ("quic", "recv_datagram") => Some(proto_udp_recv(net, args, "payload_hex")),
        ("mqtt", "send_frame") => {
            let conn = as_i64(args.first());
            let Some(raw) = from_hex(&s_arg(args, 1)) else {
                return Some(proto_net_err("invalid mqtt frame hex"));
            };
            Some(match net.write_all_bytes(conn, &raw) {
                Ok(n) => Value::Int(i64::try_from(n).unwrap_or(0)),
                Err(e) => proto_net_err(e),
            })
        }
        ("mqtt", "recv_frame") => {
            let conn = as_i64(args.first());
            let cap = usize::try_from(as_i64(args.get(1)).clamp(1, 1_048_576)).unwrap_or(65536);
            Some(match net.read_bytes(conn, cap) {
                Ok(bytes) => Value::Text(to_hex(&bytes)),
                Err(e) => proto_net_err(e),
            })
        }
        ("grpc", "send_frame") => Some(proto_grpc_send(net, args)),
        ("grpc", "recv_frame") => Some(proto_grpc_recv(net, args)),
        _ => None,
    }
}
