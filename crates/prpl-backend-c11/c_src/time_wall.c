/* Legacy scalar reads and the detailed record share the same selection logic. */
static prpl_val_t pv_wall_read(const char *method) {
    int64_t host = pv_utc_now_ns();
    pv_clock_sample_t sample = {.epoch_ns = host};
#ifdef PRPL_NTP_HOST
#if !PRPL_NTP_NET
    sample.reason = PRPL_MSG_CLOCK_DENIED;
#elif defined(PRPL_NTP_SUPPORTED)
    sample.reason = pv_ntp_query(&sample);
#else
    sample.reason = PRPL_MSG_CLOCK_UNAVAILABLE;
#endif
#endif
    if (!strcmp(method, "utc_now_ms"))
        return pv_int(sample.epoch_ns / 1000000);
    if (!strcmp(method, "utc_now_ns"))
        return pv_int(sample.epoch_ns);
    int synchronized = sample.stratum != 0;
    const char *quality = synchronized ? "unauthenticated" : sample.reason ? "fallback" : "local";
    prpl_val_t out = pv_rec_new();
    pv_rec_set_mut(out.as.rec, "host_ms", pv_int(host / 1000000));
    pv_rec_set_mut(out.as.rec, "epoch_ms", pv_int(sample.epoch_ns / 1000000));
    pv_rec_set_mut(out.as.rec, "source", pv_text(synchronized ? "ntp" : "host"));
    pv_rec_set_mut(out.as.rec, "quality", pv_text(quality));
    pv_rec_set_mut(out.as.rec, "reason", pv_text(sample.reason ? sample.reason : ""));
    pv_rec_set_mut(out.as.rec, "synchronized", pv_bool(synchronized));
    pv_rec_set_mut(out.as.rec, "attempts", pv_int(sample.attempts));
    pv_rec_set_mut(out.as.rec, "offset_us", pv_int(sample.offset_us));
    pv_rec_set_mut(out.as.rec, "delay_us", pv_int(sample.delay_us));
    pv_rec_set_mut(out.as.rec, "uncertainty_us", pv_int(sample.uncertainty_us));
    pv_rec_set_mut(out.as.rec, "stratum", pv_int(sample.stratum));
    return out;
}
